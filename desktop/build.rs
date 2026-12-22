fn main() {
    println!("cargo:rerun-if-changed=assets/lega.res");
    println!("cargo:rerun-if-env-changed=LEGABROWSER_VERSION");
    if std::env::var_os("LEGABROWSER_VERSION").is_none() {
        if let Ok(output) = std::process::Command::new("git").args(["describe", "--tags", "--abbrev=0"]).output() {
            if output.status.success() {
                println!("cargo:rustc-env=LEGABROWSER_DEV_BASE={}", String::from_utf8_lossy(&output.stdout).trim());
            }
        }
    }
    // Le .res est déjà compilé : l'éditeur de liens de MSVC l'accepte tel quel, sans outil en plus.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        println!("cargo:rustc-link-arg-bins={dir}/assets/lega.res");
    }
}
