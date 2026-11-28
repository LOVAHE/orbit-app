fn main() {
    println!("cargo:rerun-if-changed=res/orbit.rc");
    println!("cargo:rerun-if-changed=res/orbit.exe.manifest");
    println!("cargo:rerun-if-changed=res/orbit.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("res/orbit.rc", embed_resource::NONE)
            .manifest_required()
            .unwrap();
        match std::env::var("CARGO_CFG_TARGET_ENV").as_deref() {
            Ok("msvc") => println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800"),
            Ok("gnu") if std::env::var("CARGO_CFG_TARGET_ABI").as_deref() == Ok("llvm") => {
                println!("cargo:rustc-link-arg-bins=-Wl,--dependent-load-flag=0x800")
            }
            _ => {}
        }
    }
}
