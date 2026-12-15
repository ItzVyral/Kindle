//! Embarque l'icône multi-résolution et les métadonnées de version dans
//! l'exécutable Windows (Explorateur, barre des tâches, « Ouvrir avec »).

fn main() {
    println!("cargo:rerun-if-changed=kindle.rc");
    println!("cargo:rerun-if-changed=../../assets/logo/kindle.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let _ = embed_resource::compile("kindle.rc", embed_resource::NONE);
    }
}
