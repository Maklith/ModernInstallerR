fn main() {
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        embed_resource::compile("resources.rc", embed_resource::NONE);
    }
    println!("cargo:rerun-if-changed=resources.rc");
    println!("cargo:rerun-if-changed=../app.manifest");
    // Watch the directory to catch adding or removing the optional home logo.
    println!("cargo:rerun-if-changed=../installer_assets");
    println!("cargo:rustc-check-cfg=cfg(has_app_logo)");
    if std::path::Path::new("../installer_assets/Icon.png").is_file() {
        println!("cargo:rustc-cfg=has_app_logo");
    }
}
