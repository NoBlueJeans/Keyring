// Embeds the icon and the application manifest (visual styles, DPI awareness, no elevation)
// when building for Windows. On other targets (e.g. running unit tests on a Mac) it does nothing.
fn main() {
    println!("cargo:rerun-if-changed=resources/app.rc");
    println!("cargo:rerun-if-changed=resources/app.manifest");
    println!("cargo:rerun-if-changed=resources/app.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("resources/app.rc", embed_resource::NONE);
    }
}
