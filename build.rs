fn main() {
    println!("cargo:rerun-if-changed=assets/birdnest.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        // Windows shows this name above notifications.
        resource.set("FileDescription", "BirdNest");
        resource.set("ProductName", "BirdNest");
        resource.set_icon("assets/birdnest.ico");
        resource.compile().expect("embedding the icon failed");
    }
}
