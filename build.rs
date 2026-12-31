fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=icon.ico");
    if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|e| e == "gnu") {
        let out = format!("{}/app.o", std::env::var("OUT_DIR").unwrap());
        let ok = std::process::Command::new("x86_64-w64-mingw32-windres").args(["app.rc", "-O", "coff", "-o", &out]).status().is_ok_and(|s| s.success());
        if ok {
            println!("cargo:rustc-link-arg-bins={out}");
        }
    }
}
