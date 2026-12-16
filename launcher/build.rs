fn main() {
    // The app bundle (app exe + WebView2Loader.dll, as a tar.zst) is built
    // first by tools/build-exe.sh and named here.
    let bundle = std::env::var("LAE_APP_BUNDLE").unwrap_or_else(|_| "app-bundle.tar.zst".into());
    let bundle = std::path::Path::new(&bundle).canonicalize().expect("LAE_APP_BUNDLE: app bundle not found; run tools/build-exe.sh");
    println!("cargo:rerun-if-env-changed=LAE_APP_BUNDLE");
    println!("cargo:rerun-if-changed={}", bundle.display());
    println!("cargo:rustc-env=LAE_APP_BUNDLE_PATH={}", bundle.display());
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("launcher.rc", embed_resource::NONE).manifest_optional().unwrap();
    }
}
