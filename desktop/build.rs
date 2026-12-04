fn main() {
    println!("cargo:rerun-if-changed=assets/lega.res");
    // Le .res est déjà compilé : l'éditeur de liens de MSVC l'accepte tel quel, sans outil en plus.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        println!("cargo:rustc-link-arg-bins={dir}/assets/lega.res");
    }
}
