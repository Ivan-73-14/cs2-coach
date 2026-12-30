// En Windows: icono del ejecutable (recurso compilado con windres de mingw).
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
        let rc = out.join("icon.rc");
        let ico = std::fs::canonicalize("assets/icon.ico").unwrap();
        let ver = std::env::var("CARGO_PKG_VERSION").unwrap();
        let num = format!("{},0", ver.replace('.', ","));
        // SignPath exige nombre de producto y versión en las propiedades del ejecutable.
        let info = format!(
            r#"1 VERSIONINFO
FILEVERSION {num}
PRODUCTVERSION {num}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "ProductName", "CS2 Coach"
      VALUE "ProductVersion", "{ver}"
      VALUE "FileDescription", "CS2 Coach"
      VALUE "FileVersion", "{ver}"
      VALUE "InternalName", "cs2coach"
      VALUE "OriginalFilename", "CS2Coach.exe"
      VALUE "LegalCopyright", "MIT License"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"#
        );
        std::fs::write(&rc, format!("1 ICON \"{}\"\n{info}", ico.display().to_string().replace('\\', "/"))).unwrap();
        let res = out.join("icon.res.o");
        let ok = std::process::Command::new("x86_64-w64-mingw32-windres")
            .args(["-O", "coff", "-i"]).arg(&rc).arg("-o").arg(&res).status().map(|s| s.success()).unwrap_or(false);
        if ok {
            println!("cargo:rustc-link-arg={}", res.display());
        } else {
            println!("cargo:warning=windres ha fallado: el .exe saldrá sin icono ni datos de versión");
        }
    }
}
