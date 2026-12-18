fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=assets/active.ico");
    println!("cargo:rerun-if-changed=assets/paused.ico");

    // Los recursos solo existen en el binario de Windows.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("app.rc", embed_resource::NONE)
            .manifest_required()
            .expect("no se pudieron incrustar los recursos de Windows");
    }
}
