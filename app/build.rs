fn main() {
    println!("cargo:rerun-if-changed=recursos");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut r = winresource::WindowsResource::new();
        r.set_icon_with_id("recursos/icone.ico", "1");
        r.set_manifest_file("recursos/app.manifest");
        r.set("ProductName", "Modpack Madness");
        r.set("FileDescription", "Modpack Madness");
        r.compile().expect("falha ao compilar os recursos do Windows");
    }
}
