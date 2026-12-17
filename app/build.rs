// En Windows: icono del ejecutable (recurso compilado con windres de mingw).
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
        let rc = out.join("icon.rc");
        let ico = std::fs::canonicalize("assets/icon.ico").unwrap();
        std::fs::write(&rc, format!("1 ICON \"{}\"\n", ico.display().to_string().replace('\\', "/"))).unwrap();
        let res = out.join("icon.res.o");
        let ok = std::process::Command::new("x86_64-w64-mingw32-windres")
            .args(["-O", "coff", "-i"]).arg(&rc).arg("-o").arg(&res).status().map(|s| s.success()).unwrap_or(false);
        if ok {
            println!("cargo:rustc-link-arg={}", res.display());
        }
    }
}
