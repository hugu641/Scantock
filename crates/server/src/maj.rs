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

/// Extrait un numéro de version « 1.2.3 » d'un tag (« v1.2.3 », « v.1.2.3 »,
/// « 1.2.3-beta »…). Vide si le tag ne contient pas de numéro.
fn version_depuis_tag(tag: &str) -> String {
    let apres = tag.trim_start_matches(|c: char| !c.is_ascii_digit());
    apres
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect()
}

/// Dernière version publiée de l'application (release GitHub), pour le popup de
/// mise à jour de l'application de bureau / mobile.
#[derive(Debug, Clone, Serialize)]
pub struct DerniereRelease {
    /// Numéro normalisé, ex : « 0.1.2 ».
    pub version: String,
    /// Tag brut de la release, ex : « v0.1.2 ».
    pub tag: String,
    /// Nom affiché de la release.
    pub nom: String,
    /// Notes de version (markdown) : ce qui a changé.
    pub notes: String,
    /// Page de la release.
    pub url: String,
    /// Date de publication (ISO 8601).
    pub date: String,
    /// Lien direct de l'APK Android, s'il est présent.
    pub apk: Option<String>,
    /// Lien direct de l'installeur Windows (.exe), s'il est présent.
    pub installeur_windows: Option<String>,
    /// Lien direct de l'AppImage Linux (x86_64), s'il est présent.
    pub appimage_linux: Option<String>,
}

static CACHE_RELEASE: Mutex<Option<(Instant, DerniereRelease)>> = Mutex::new(None);
const DUREE_CACHE_RELEASE: Duration = Duration::from_secs(300);

/// Interroge GitHub pour la dernière release publiée (avec un cache de 5 minutes).
pub async fn derniere_release() -> Result<DerniereRelease, String> {
    if let Ok(c) = CACHE_RELEASE.lock() {
        if let Some((quand, v)) = c.as_ref() {
            if quand.elapsed() < DUREE_CACHE_RELEASE {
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
    let api = std::env::var("SCANTOCK_GITHUB_API")
        .ok()
        .filter(|u| u.starts_with("http"))
        .unwrap_or_else(|| "https://api.github.com".to_string());
    let url = format!(
        "{}/repos/{}/releases/latest",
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
    let tag = v["tag_name"].as_str().unwrap_or("").to_string();
    if tag.is_empty() {
        return Err("Aucune release publiée".into());
    }
    let (mut apk, mut installeur_windows, mut appimage_linux) = (None, None, None);
    if let Some(assets) = v["assets"].as_array() {
        for a in assets {
            let nom = a["name"].as_str().unwrap_or("");
            let lien = a["browser_download_url"].as_str().unwrap_or("").to_string();
            if lien.is_empty() {
                continue;
            }
            if nom.ends_with(".apk") {
                apk = Some(lien);
            } else if installeur_windows.is_none() && nom.ends_with("-setup.exe") {
                installeur_windows = Some(lien);
            } else if appimage_linux.is_none() && nom.ends_with(".AppImage") {
                appimage_linux = Some(lien);
            }
        }
    }
    let r = DerniereRelease {
        version: version_depuis_tag(&tag),
        nom: v["name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(&tag)
            .to_string(),
        notes: v["body"].as_str().unwrap_or("").to_string(),
        url: v["html_url"].as_str().unwrap_or("").to_string(),
        date: v["published_at"].as_str().unwrap_or("").to_string(),
        tag,
        apk,
        installeur_windows,
        appimage_linux,
    };
    if let Ok(mut c) = CACHE_RELEASE.lock() {
        *c = Some((Instant::now(), r.clone()));
    }
    Ok(r)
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
