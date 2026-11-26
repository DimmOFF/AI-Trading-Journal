fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");

    // `include_dir!` in src/web.rs fails with a cryptic message when the SPA is missing.
    let dist = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("web")
        .join("dist")
        .join("index.html");
    if !dist.exists() {
        panic!(
            "web/dist is missing: run `npm ci && npm run build` in web/ \
             (or scripts/build-windows.cmd) before cargo build"
        );
    }

    // The icon resource is a Windows-only concern; other targets get it from the bundle.
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("assets/icon.ico")
        .compile()
        .expect("embed assets/icon.ico into the executable");
}
