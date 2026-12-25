//! Gives the Windows program its icon.

fn main() {
    println!("cargo:rerun-if-changed=../../assets/TM-80.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon_with_id("../../assets/TM-80.ico", "1");
        // Only needed for the icon, so a missing resource compiler is not fatal.
        if let Err(e) = resource.compile() {
            println!("cargo:warning=built without an icon: {e}");
        }
    }
}
