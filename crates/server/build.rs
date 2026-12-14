//! Choisit le dossier de l'interface web à intégrer au binaire.
//!
//! Si `frontend/dist` n'a pas été compilé (`npm run build`), une page
//! d'explication est intégrée à la place : le serveur compile toujours.

use std::path::PathBuf;

fn main() {
    let racine = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let dist = std::env::var("SCANTOCK_FRONTEND_DIST")
        .map(PathBuf::from)
        .unwrap_or_else(|_| racine.join("../../frontend/dist"));
    println!("cargo:rerun-if-env-changed=SCANTOCK_FRONTEND_DIST");
    println!("cargo:rerun-if-changed={}", dist.display());
    println!(
        "cargo:rerun-if-changed={}",
        dist.join("index.html").display()
    );

    let dossier = if dist.join("index.html").exists() {
        dist.canonicalize().unwrap_or(dist)
    } else {
        let secours = PathBuf::from(std::env::var("OUT_DIR").unwrap_or_default()).join("secours");
        let _ = std::fs::create_dir_all(&secours);
        let _ = std::fs::write(
            secours.join("index.html"),
            "<!doctype html><html lang=\"fr\"><meta charset=\"utf-8\"><title>Scantock</title>\
             <body style=\"font-family:sans-serif;padding:2rem\"><h1>Scantock</h1>\
             <p>L'interface web n'a pas été compilée. Lancez <code>npm ci &amp;&amp; npm run build</code> \
             dans le dossier <code>frontend/</code>, puis recompilez le serveur.</p>\
             <p>L'API est disponible sous <code>/api/v1</code>.</p></body></html>",
        );
        println!("cargo:warning=frontend/dist absent : page de secours intégrée");
        secours
    };
    println!(
        "cargo:rustc-env=SCANTOCK_FRONTEND_DIR={}",
        dossier.display()
    );

    // Version du code (commit Git), pour le bouton « Vérifier les mises à jour ».
    // Fournie par les scripts de mise à jour (variable SCANTOCK_COMMIT, y compris
    // dans Docker), sinon lue dans le dépôt Git local s'il existe.
    println!("cargo:rerun-if-env-changed=SCANTOCK_COMMIT");
    let commit = std::env::var("SCANTOCK_COMMIT")
        .ok()
        .filter(|c| !c.trim().is_empty())
        .or_else(|| {
            std::process::Command::new("git")
                .args(["rev-parse", "HEAD"])
                .current_dir(&racine)
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        })
        .unwrap_or_default();
    println!("cargo:rustc-env=SCANTOCK_COMMIT={commit}");
}
