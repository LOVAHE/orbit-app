fn main() {
    println!("cargo:rerun-if-changed=res/orbit.rc");
    println!("cargo:rerun-if-changed=res/orbit.exe.manifest");
    println!("cargo:rerun-if-changed=res/orbit.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("res/orbit.rc", embed_resource::NONE)
            .manifest_required()
            .unwrap();
    }
}
