# ModernInstallerR

Build the Windows installer and its embedded uninstaller from this repository alone. The consuming product supplies its files in `installer_assets/` before building. No parent repository or product-specific build tool is required.

## Product inputs

- `info.json`: product metadata. `DisplayName` supplies the installer title, and `DisplayVersion` is the incoming version. The uninstaller uses the installed display name when available, otherwise `DisplayName`.
- `ApplicationUUID` (required, not tracked): write a unique UUID for each new product (for example, generate one once with `[guid]::NewGuid()` in PowerShell). This identifies the installation in the Windows registry. For an existing product, supply its original file unchanged across updates. Never reuse another product's UUID. Supply the product license in `Agreement.txt`.
- `Icon.png`: the regular product logo for both the installer and uninstaller home pages. It keeps its aspect ratio. If missing or undecodable, the installer falls back to `IconPack.png` and the uninstaller to `IconUninstall.png`.
- `IconPack.ico` and `IconPack.png`: installer executable, title bar and completion page. `IconUninstall.ico` and `IconUninstall.png`: uninstaller executable, title bar and completion page. Use matching square images for each pair.
- `App.zip`: application files with the executable at the path given by `CanExecutePath`. For multiple archives use `InstallPackages` in `info.json`. Build from a clean assets directory: the build embeds every supported archive it finds there.

Minimal `info.json` for one archive:

```json
{
  "DisplayName": "Example App",
  "DisplayVersion": "1.0.0",
  "Publisher": "Example Publisher",
  "DisplayIcon": "",
  "CanExecutePath": "Example.exe",
  "Is64": true
}
```

## Build and verify

On Windows with Rust MSVC, Visual Studio C++ build tools and the Windows SDK, run from the repository root:

```powershell
./scripts/build_release.ps1 -Target x86_64-pc-windows-msvc
```

The executable test harnesses inherit the administrator manifest. In a non-elevated PowerShell session, run the tests as the current user in a child process (does not change the release manifest):

```powershell
cmd /d /c 'set "__COMPAT_LAYER=RunAsInvoker" && cargo test && cargo test --manifest-path modern_uninstaller_r/Cargo.toml'
```

Check both executables under `dist/<target>/` in Explorer and open each GUI to verify the title and panel artwork. Close without installing or uninstalling. To test product isolation, build again with different product metadata and icon pairs; both the standalone and embedded uninstaller should reflect the new inputs.
