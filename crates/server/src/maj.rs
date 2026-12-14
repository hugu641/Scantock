//! Vérification des mises à jour (dernière version sur GitHub) et demande de mise à
//! jour depuis l'interface.
//!
//! Le serveur ne peut pas se reconstruire lui-même (il tourne souvent dans Docker) :
//! il dépose une demande (`data/.demande-maj`), prise en charge par le programme de
//! mise à jour du PC (minuterie systemd sous Linux, tâche planifiée sous Windows),
//! qui écrit le résultat dans `data/.maj-resultat`.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;

/// Dépôt GitHub suivi (modifiable pour un « fork » avec SCANTOCK_DEPOT).
pub fn depot() -> String {
    std::env::var("SCANTOCK_DEPOT")
        .ok()
        .filter(|d| d.contains('/') && !d.contains(".."))
        .unwrap_or_else(|| "hugu641/Scantock".to_string())
}

/// Commit Git compilé dans ce serveur (vide si inconnu).
pub fn commit_compile() -> &'static str {
    env!("SCANTOCK_COMMIT")
}

/// Dernière version publiée sur la branche principale du dépôt.
#[derive(Debug, Clone, Serialize)]
pub struct DerniereVersion {
    pub commit: String,
    pub message: String,
    pub date: String,
}

/// Cache des appels à GitHub (limite de 60 requêtes par heure sans compte).
static CACHE: Mutex<Option<(Instant, DerniereVersion)>> = Mutex::new(None);
const DUREE_CACHE: Duration = Duration::from_secs(60);

/// Interroge GitHub (avec un cache d'une minute).
pub async fn derniere_version() -> Result<DerniereVersion, String> {
    if let Ok(c) = CACHE.lock() {
        if let Some((quand, v)) = c.as_ref() {
            if quand.elapsed() < DUREE_CACHE {
                return Ok(v.clone());
            }
        }
    }
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(concat!("Scantock/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;
    // SCANTOCK_GITHUB_API : autre adresse d'API (GitHub Enterprise, tests).
    let api = std::env::var("SCANTOCK_GITHUB_API")
        .ok()
        .filter(|u| u.starts_with("http"))
        .unwrap_or_else(|| "https://api.github.com".to_string());
    let url = format!(
        "{}/repos/{}/commits/main",
        api.trim_end_matches('/'),
        depot()
    );
    let rep = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|_| "GitHub injoignable (pas de connexion Internet ?)".to_string())?;
    if !rep.status().is_success() {
        return Err(format!("GitHub a répondu {}", rep.status()));
    }
    let v: Value = rep.json().await.map_err(|e| e.to_string())?;
    let message = v["commit"]["message"]
        .as_str()
        .unwrap_or("")
        .lines()
        .next()
        .unwrap_or("")
        .to_string();
    let d = DerniereVersion {
        commit: v["sha"].as_str().unwrap_or("").to_string(),
        message,
        date: v["commit"]["committer"]["date"]
            .as_str()
            .unwrap_or("")
            .to_string(),
    };
    if d.commit.is_empty() {
        return Err("Réponse de GitHub inattendue".into());
    }
    if let Ok(mut c) = CACHE.lock() {
        *c = Some((Instant::now(), d.clone()));
    }
    Ok(d)
}

/// Fichier de demande lu par le programme de mise à jour du PC.
pub const FICHIER_DEMANDE: &str = ".demande-maj";
/// Résultat de la dernière mise à jour, écrit par le programme de mise à jour.
pub const FICHIER_RESULTAT: &str = ".maj-resultat";

/// Dépose une demande de mise à jour.
pub fn demander(dossier: &Path, par: &str) -> std::io::Result<()> {
    std::fs::write(
        dossier.join(FICHIER_DEMANDE),
        format!("{}\t{par}\n", chrono::Utc::now().to_rfc3339()),
    )
}

/// Date de la demande en attente (non encore prise en charge), s'il y en a une.
pub fn demande_en_attente(dossier: &Path) -> Option<String> {
    let texte = std::fs::read_to_string(dossier.join(FICHIER_DEMANDE)).ok()?;
    Some(texte.split('\t').next().unwrap_or("").trim().to_string())
}

/// Dernier résultat écrit par le programme de mise à jour (JSON), s'il existe.
pub fn dernier_resultat(dossier: &Path) -> Option<Value> {
    let texte = std::fs::read_to_string(dossier.join(FICHIER_RESULTAT)).ok()?;
    serde_json::from_str(texte.trim_start_matches('\u{feff}')).ok()
}
