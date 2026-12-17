//! Sauvegardes automatiques : une copie de la base chaque jour ouvré (lundi à vendredi),
//! conservée deux semaines puis supprimée. Elles sont rangées dans `data/sauvegardes/`.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use chrono::{Datelike, Local, Weekday};
use scantock_core::Base;
use serde::Serialize;

/// Durée de conservation d'une sauvegarde.
const CONSERVATION_JOURS: u64 = 14;

#[derive(Debug, Serialize)]
pub struct Sauvegarde {
    pub nom: String,
    pub date: String,
    pub octets: u64,
}

pub fn dossier(donnees: &Path) -> PathBuf {
    donnees.join("sauvegardes")
}

/// Un nom de fichier de sauvegarde valide : `sauvegarde-AAAA-MM-JJ.db` (rien d'autre).
pub fn nom_valide(nom: &str) -> bool {
    let b = nom.as_bytes();
    nom.len() == 24
        && nom.starts_with("sauvegarde-")
        && nom.ends_with(".db")
        && b[15] == b'-'
        && b[18] == b'-'
        && nom[11..15].bytes().all(|c| c.is_ascii_digit())
        && nom[16..18].bytes().all(|c| c.is_ascii_digit())
        && nom[19..21].bytes().all(|c| c.is_ascii_digit())
}

/// Liste les sauvegardes, les plus récentes d'abord.
pub fn lister(donnees: &Path) -> Vec<Sauvegarde> {
    let mut liste: Vec<Sauvegarde> = std::fs::read_dir(dossier(donnees))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let nom = e.file_name().to_string_lossy().into_owned();
            nom_valide(&nom).then(|| Sauvegarde {
                date: nom[11..21].to_string(),
                octets: e.metadata().map(|m| m.len()).unwrap_or(0),
                nom,
            })
        })
        .collect();
    liste.sort_by(|a, b| b.nom.cmp(&a.nom));
    liste
}

/// Supprime les sauvegardes de plus de deux semaines ; renvoie le nombre supprimé.
pub fn purger(donnees: &Path) -> usize {
    let limite = SystemTime::now() - Duration::from_secs(CONSERVATION_JOURS * 86_400);
    let mut n = 0;
    for s in lister(donnees) {
        let chemin = dossier(donnees).join(&s.nom);
        let vieille = std::fs::metadata(&chemin)
            .and_then(|m| m.modified())
            .map(|d| d < limite)
            .unwrap_or(false);
        if vieille && std::fs::remove_file(&chemin).is_ok() {
            n += 1;
        }
    }
    n
}

/// Écrit la sauvegarde d'aujourd'hui si c'est un jour ouvré et qu'elle n'existe pas encore.
pub async fn sauvegarde_du_jour(base: &Base, donnees: &Path) {
    let maintenant = Local::now();
    if matches!(maintenant.weekday(), Weekday::Sat | Weekday::Sun) {
        return;
    }
    let dir = dossier(donnees);
    let nom = format!("sauvegarde-{}.db", maintenant.format("%Y-%m-%d"));
    let chemin = dir.join(&nom);
    if chemin.exists() || std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    // Écriture dans un fichier temporaire puis renommage : jamais de sauvegarde à moitié écrite.
    let temp = dir.join(format!("{nom}.partiel"));
    let _ = std::fs::remove_file(&temp);
    match base.sauvegarder(&temp).await {
        Ok(()) => {
            if std::fs::rename(&temp, &chemin).is_ok() {
                tracing::info!("sauvegarde automatique : {nom}");
            }
        }
        Err(e) => {
            let _ = std::fs::remove_file(&temp);
            tracing::warn!("sauvegarde automatique impossible : {e}");
        }
    }
    purger(donnees);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seuls_les_noms_attendus_sont_acceptes() {
        assert!(nom_valide("sauvegarde-2026-12-17.db"));
        assert!(!nom_valide("../sauvegarde-2026-12-17.db"));
        assert!(!nom_valide("sauvegarde-2026-12-17.db.partiel"));
        assert!(!nom_valide("sauvegarde-aaaa-12-17.db"));
        assert!(!nom_valide("x"));
    }

    #[test]
    fn la_purge_garde_les_recentes() {
        let d = tempfile::tempdir().unwrap();
        let dir = dossier(d.path());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("sauvegarde-2026-12-16.db"), b"x").unwrap();
        assert_eq!(purger(d.path()), 0);
        assert_eq!(lister(d.path()).len(), 1);
        // Une sauvegarde datée de 15 jours est supprimée.
        let vieille = dir.join("sauvegarde-2026-11-30.db");
        std::fs::write(&vieille, b"x").unwrap();
        let ancien = SystemTime::now() - Duration::from_secs(15 * 86_400);
        std::fs::File::options()
            .write(true)
            .open(&vieille)
            .unwrap()
            .set_modified(ancien)
            .unwrap();
        assert_eq!(purger(d.path()), 1);
        assert_eq!(lister(d.path()).len(), 1);
    }
}
