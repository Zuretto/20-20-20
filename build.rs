// Embed the app's Info.plist into the binary too, so macOS knows why we want
// the camera (NSCameraUsageDescription) even when run outside the .app bundle.
fn main() {
    let plist = format!("{}/packaging/Info.plist", std::env::var("CARGO_MANIFEST_DIR").unwrap());
    println!("cargo:rerun-if-changed=packaging/Info.plist");
    println!("cargo:rustc-link-arg-bins=-Wl,-sectcreate,__TEXT,__info_plist,{plist}");
}
