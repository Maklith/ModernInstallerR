use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{Read, Seek};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use anyhow::{Context, Result, ensure};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_SHA512_ALG_HANDLE, BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptCreateHash, BCryptDestroyHash,
    BCryptFinishHash, BCryptGenRandom, BCryptHashData, CERT_NAME_ATTR_TYPE, CertGetNameStringW,
    szOID_ORGANIZATION_NAME,
};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
    WTD_CHOICE_FILE, WTD_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT, WTD_STATEACTION_CLOSE,
    WTD_STATEACTION_VERIFY, WTD_UI_NONE, WTHelperGetProvCertFromChain,
    WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrustEx,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateDirectoryW, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

pub(crate) fn system_directory() -> Result<PathBuf> {
    let mut buffer = [0; 260];
    // SAFETY: the capacity is specified in UTF-16 code units.
    let len = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    ensure!(
        len > 0 && len < buffer.len(),
        "invalid Windows system directory"
    );
    Ok(OsString::from_wide(&buffer[..len]).into())
}

pub(crate) struct DependencyDownload(pub PathBuf);

impl DependencyDownload {
    pub(crate) fn create(file_name: &str) -> Result<Self> {
        // The installer runs elevated. Keep the entire path outside the user's mutable TEMP tree.
        let system = system_directory()?;
        let root = system
            .parent()
            .context("missing Windows directory")?
            .join("Temp");
        ensure!(
            fs::symlink_metadata(&root)?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
            "unexpected Windows Temp reparse point"
        );
        let mut random = [0; 16];
        // SAFETY: CNG fills the supplied fixed-size buffer with system random bytes.
        check_cng(unsafe {
            BCryptGenRandom(
                null_mut(),
                random.as_mut_ptr(),
                16,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        })?;
        let dir = root.join(format!(
            "ModernInstaller-{:032x}",
            u128::from_le_bytes(random)
        ));
        let wide: Vec<_> = dir.as_os_str().encode_wide().chain([0]).collect();
        // Create once, with a protected inheritable ACL for Administrators and SYSTEM from birth.
        let mut descriptor = null_mut();
        unsafe {
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                windows_sys::core::w!("O:BAD:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)"),
                SDDL_REVISION_1,
                &mut descriptor,
                null_mut(),
            ) == 0
            {
                return Err(std::io::Error::last_os_error().into());
            }
            let attributes = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor,
                bInheritHandle: 0,
            };
            let created = CreateDirectoryW(wide.as_ptr(), &attributes);
            let error = std::io::Error::last_os_error();
            LocalFree(descriptor);
            if created == 0 {
                return Err(error.into());
            }
        }
        Ok(Self(dir.join(file_name)))
    }
}

impl Drop for DependencyDownload {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        if let Some(dir) = self.0.parent() {
            let _ = fs::remove_dir(dir);
        }
    }
}

pub(crate) fn decode_sha512(value: &str) -> Result<[u8; 64]> {
    ensure!(
        value.len() == 128 && value.bytes().all(|c| c.is_ascii_hexdigit()),
        "dependency SHA-512 must contain exactly 128 hexadecimal characters"
    );
    let mut digest = [0; 64];
    for (i, byte) in digest.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[2 * i..2 * i + 2], 16)?;
    }
    Ok(digest)
}

pub(crate) fn open_verified_dependency(path: &Path, expected: &[u8; 64]) -> Result<File> {
    // Keep this handle open through process exit. Only concurrent reads are allowed.
    let mut file = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let metadata = file.metadata()?;
    ensure!(
        metadata.is_file() && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "expected a regular dependency file"
    );
    ensure!(
        &sha512(&mut file)? == expected,
        "dependency SHA-512 mismatch"
    );
    file.rewind()?;
    verify_microsoft_authenticode(path, &file)?;
    Ok(file)
}

fn check_cng(status: i32) -> Result<()> {
    ensure!(status >= 0, "Windows CNG failed (NTSTATUS 0x{status:08X})");
    Ok(())
}

fn sha512(file: &mut File) -> Result<[u8; 64]> {
    let mut hash = null_mut();
    // SAFETY: CNG allocates its hash object and releases it via BCryptDestroyHash below.
    check_cng(unsafe {
        BCryptCreateHash(
            BCRYPT_SHA512_ALG_HANDLE,
            &mut hash,
            null_mut(),
            0,
            std::ptr::null(),
            0,
            0,
        )
    })?;
    let result = (|| {
        let mut buffer = [0; 64 * 1024];
        loop {
            let count = file.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            check_cng(unsafe { BCryptHashData(hash, buffer.as_ptr(), count as u32, 0) })?;
        }
        let mut digest = [0; 64];
        check_cng(unsafe { BCryptFinishHash(hash, digest.as_mut_ptr(), digest.len() as u32, 0) })?;
        Ok(digest)
    })();
    unsafe { BCryptDestroyHash(hash) };
    result
}

fn verify_microsoft_authenticode(path: &Path, file: &File) -> Result<()> {
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut input = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: wide.as_ptr(),
        hFile: file.as_raw_handle(),
        pgKnownSubject: null_mut(),
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: unused optional fields are null/zero. All inputs outlive both WinTrust calls.
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut input },
        dwProvFlags: WTD_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT,
        dwStateAction: WTD_STATEACTION_VERIFY,
        ..unsafe { std::mem::zeroed() }
    };
    let status = unsafe { WinVerifyTrustEx(null_mut(), &mut action, &mut data) };
    // Read the verified leaf's organization, never a timestamp signer or a display-name substring.
    // SAFETY: the provider owns the chain and certificates until WTD_STATEACTION_CLOSE.
    let result = (|| unsafe {
        ensure!(
            status == 0,
            "untrusted dependency Authenticode signature (0x{status:08X})"
        );
        ensure!(!data.hWVTStateData.is_null(), "missing WinTrust state");
        let provider = WTHelperProvDataFromStateData(data.hWVTStateData);
        ensure!(!provider.is_null(), "missing WinTrust provider");
        let signer = WTHelperGetProvSignerFromChain(provider, 0, 0, 0);
        ensure!(
            !signer.is_null() && (*signer).dwError == 0,
            "missing trusted signer"
        );
        let leaf = WTHelperGetProvCertFromChain(signer, 0)
            .as_ref()
            .context("missing signer certificate")?;
        ensure!(!leaf.pCert.is_null(), "missing signer certificate context");
        let mut name = [0; 256];
        let len = CertGetNameStringW(
            leaf.pCert,
            CERT_NAME_ATTR_TYPE,
            0,
            szOID_ORGANIZATION_NAME.cast(),
            name.as_mut_ptr(),
            name.len() as u32,
        ) as usize;
        ensure!(
            len > 1
                && len <= name.len()
                && name[..len - 1]
                    .iter()
                    .copied()
                    .eq("Microsoft Corporation".encode_utf16()),
            "dependency Authenticode publisher is not Microsoft Corporation"
        );
        Ok(())
    })();
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    unsafe { WinVerifyTrustEx(null_mut(), &mut action, &mut data) };
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha512_requires_exact_hex_and_matches_the_standard_vector() -> Result<()> {
        let abc = concat!(
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a",
            "2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
        );
        for invalid in [
            String::new(),
            "1".repeat(127),
            "0".repeat(129),
            "g".repeat(128),
            "é".repeat(64),
        ] {
            assert!(decode_sha512(&invalid).is_err());
        }
        let path =
            std::env::temp_dir().join(format!("modern-installer-{}-abc.exe", std::process::id()));
        let mut file = File::create_new(&path)?;
        std::io::Write::write_all(&mut file, b"abc")?;
        drop(file);
        let digest = decode_sha512(&abc.to_ascii_uppercase())?;
        let mismatch = open_verified_dependency(&path, &[0; 64]).unwrap_err();
        let unsigned = open_verified_dependency(&path, &digest).unwrap_err();
        fs::remove_file(path)?;
        assert!(mismatch.to_string().contains("SHA-512 mismatch"));
        assert!(
            unsigned
                .to_string()
                .contains("untrusted dependency Authenticode signature")
        );
        Ok(())
    }

    #[test]
    #[ignore = "requires a locally supplied Microsoft-signed executable and online revocation checks"]
    fn verified_microsoft_file_stays_locked_until_release() -> Result<()> {
        let source = std::env::var("INSTALLER_TEST_SIGNED_FILE")?;
        let expected = decode_sha512(&std::env::var("INSTALLER_TEST_SHA512")?)?;
        let path = std::env::temp_dir().join(format!(
            "modern-installer-{}-signed.exe",
            std::process::id()
        ));
        let mut copy = File::create_new(&path)?;
        std::io::copy(&mut File::open(source)?, &mut copy)?;
        drop(copy);
        let result = (|| -> Result<()> {
            let verified = open_verified_dependency(&path, &expected)?;
            assert!(File::options().write(true).open(&path).is_err());
            assert!(fs::rename(&path, path.with_extension("old")).is_err());
            assert!(fs::remove_file(&path).is_err());
            drop(verified);
            Ok(())
        })();
        fs::remove_file(path)?;
        result
    }
}
