//! Routes de l'assistant d'import (Excel, LibreOffice, CSV, Google Sheets).
//!
//! 1. `POST /import/fichier` ou `/import/lien` : lit le fichier, l'analyse et renvoie
//!    la proposition (feuille, ligne des titres, rôle de chaque colonne, aperçu) ;
//! 2. `POST /import/analyser` : refait l'aperçu avec les choix de l'utilisateur ;
//! 3. `POST /import/appliquer` : importe.

use std::collections::HashSet;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::State;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use scantock_core::echanges::{LigneImport, ModeQuantite};
use scantock_core::import_fichier::{self, Analyse, Feuille, Role};
use scantock_core::modeles::Role as RoleUtilisateur;

use crate::api::QueryFr;
use crate::auth::{Auth, JsonFr};
use crate::erreur::{ApiErreur, ApiResultat};
use crate::etat::{Etat, Evenement};

/// Taille maximale d'un fichier téléchargé depuis un lien.
const TAILLE_MAX_LIEN: usize = 30 * 1024 * 1024;

/// Article de l'aperçu.
#[derive(Serialize)]
struct ArticleApercu {
    #[serde(flatten)]
    ligne: LigneImport,
    existant: bool,
}

/// Réponse commune : proposition d'import et aperçu.
async fn reponse(
    etat: &Etat,
    jeton: &str,
    nom: &str,
    feuilles: &[Feuille],
    index: usize,
    ligne_titres: Option<Option<usize>>,
    roles: Option<Vec<Role>>,
) -> ApiResultat<Json<Value>> {
    let index = index.min(feuilles.len().saturating_sub(1));
    let f = &feuilles[index];
    let mut analyse: Analyse = import_fichier::analyser(f, ligne_titres);
    // Rôles choisis par l'utilisateur : ils remplacent ceux de l'analyse.
    if let Some(roles) = roles {
        for (c, r) in analyse.colonnes.iter_mut().zip(roles) {
            if c.role != r {
                c.role = r;
                c.confiance = 100;
                c.explication = "choisi par vous".into();
            }
        }
    }
    let roles: Vec<Role> = analyse.colonnes.iter().map(|c| c.role).collect();
    let extraction = import_fichier::extraire(f, analyse.ligne_titres, &roles);
    analyse.nb_articles = extraction.lignes.len();
    let connus: HashSet<String> = etat.base.tous_les_codes().await?;
    let existant = |l: &LigneImport| l.code.as_ref().is_some_and(|c| connus.contains(c));
    let nb_existants = extraction.lignes.iter().filter(|l| existant(l)).count();
    let apercu: Vec<ArticleApercu> = extraction
        .lignes
        .iter()
        .take(15)
        .map(|l| ArticleApercu {
            existant: existant(l),
            ligne: l.clone(),
        })
        .collect();
    // Début brut de la feuille : pour choisir la ligne des titres à la main.
    let brut: Vec<&Vec<String>> = f.lignes.iter().take(12).collect();
    Ok(Json(json!({
        "jeton": jeton,
        "nom_fichier": nom,
        "feuilles": feuilles.iter().map(|f| json!({ "nom": f.nom, "lignes": f.lignes.len() })).collect::<Vec<_>>(),
        "feuille": index,
        "analyse": analyse,
        "apercu": apercu,
        "nb_nouveaux": extraction.lignes.len() - nb_existants,
        "nb_existants": nb_existants,
        "debut_feuille": brut,
    })))
}

#[derive(Deserialize)]
pub struct NomFichier {
    #[serde(default)]
    nom: Option<String>,
}

/// Envoi d'un fichier (corps brut).
pub async fn fichier(
    State(etat): State<Etat>,
    auth: Auth,
    QueryFr(q): QueryFr<NomFichier>,
    corps: Bytes,
) -> ApiResultat<Json<Value>> {
    auth.exiger(RoleUtilisateur::Utilisateur)?;
    if corps.is_empty() {
        return Err(ApiErreur::invalide("Fichier vide"));
    }
    let nom = q.nom.unwrap_or_else(|| "fichier".into());
    let octets = corps.to_vec();
    let nom_lecture = nom.clone();
    // Lecture d'un gros classeur : hors du fil principal.
    let feuilles =
        tokio::task::spawn_blocking(move || import_fichier::lire_classeur(&octets, &nom_lecture))
            .await
            .map_err(ApiErreur::interne)??;
    let index = import_fichier::meilleure_feuille(&feuilles);
    let jeton = etat.garder_import(nom.clone(), feuilles.clone());
    reponse(&etat, &jeton, &nom, &feuilles, index, None, None).await
}

#[derive(Deserialize)]
pub struct Lien {
    url: String,
}

/// Adresse de téléchargement d'un lien Google Sheets (sinon le lien tel quel).
fn adresse_telechargement(url: &str) -> Option<String> {
    let url = url.trim();
    if !url.starts_with("https://") {
        return None;
    }
    if let Some(reste) = url.split("docs.google.com/spreadsheets/d/").nth(1) {
        // Feuille « publiée sur le Web » : /d/e/<id>/pubhtml
        if let Some(publie) = reste.strip_prefix("e/") {
            let id: String = publie
                .chars()
                .take_while(|c| *c != '/' && *c != '?' && *c != '#')
                .collect();
            return Some(format!(
                "https://docs.google.com/spreadsheets/d/e/{id}/pub?output=xlsx"
            ));
        }
        let id: String = reste
            .chars()
            .take_while(|c| *c != '/' && *c != '?' && *c != '#')
            .collect();
        if id.is_empty() {
            return None;
        }
        return Some(format!(
            "https://docs.google.com/spreadsheets/d/{id}/export?format=xlsx"
        ));
    }
    Some(url.to_string())
}

/// Import depuis un lien (Google Sheets partagé, ou lien direct vers un fichier).
pub async fn lien(
    State(etat): State<Etat>,
    auth: Auth,
    JsonFr(l): JsonFr<Lien>,
) -> ApiResultat<Json<Value>> {
    auth.exiger(RoleUtilisateur::Utilisateur)?;
    let url = adresse_telechargement(&l.url).ok_or_else(|| {
        ApiErreur::invalide("Lien invalide : collez l'adresse https:// de la feuille")
    })?;
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .user_agent(concat!("Scantock/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(ApiErreur::interne)?;
    let rep = client
        .get(&url)
        .send()
        .await
        .map_err(|_| ApiErreur::invalide("Téléchargement impossible (connexion Internet ?)"))?;
    let partage = "La feuille n'est pas accessible : dans Google Sheets, cliquez sur « Partager » \
                   puis « Tous les utilisateurs disposant du lien » (lecteur).";
    if !rep.status().is_success() {
        return Err(ApiErreur::invalide(partage));
    }
    let html = rep
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|t| t.contains("text/html"));
    if html {
        // Page de connexion Google au lieu du fichier.
        return Err(ApiErreur::invalide(partage));
    }
    let octets = rep
        .bytes()
        .await
        .map_err(|_| ApiErreur::invalide("Téléchargement interrompu"))?;
    if octets.len() > TAILLE_MAX_LIEN {
        return Err(ApiErreur::invalide("Fichier trop volumineux (30 Mo max.)"));
    }
    let nom = if url.contains("docs.google.com") {
        "Google Sheets".to_string()
    } else {
        url.rsplit('/').next().unwrap_or("fichier").to_string()
    };
    let octets = octets.to_vec();
    let nom_lecture = nom.clone();
    let feuilles =
        tokio::task::spawn_blocking(move || import_fichier::lire_classeur(&octets, &nom_lecture))
            .await
            .map_err(ApiErreur::interne)??;
    let index = import_fichier::meilleure_feuille(&feuilles);
    let jeton = etat.garder_import(nom.clone(), feuilles.clone());
    reponse(&etat, &jeton, &nom, &feuilles, index, None, None).await
}

/// Réglages de l'utilisateur pour l'aperçu ou l'import.
#[derive(Deserialize)]
pub struct Reglages {
    jeton: String,
    #[serde(default)]
    feuille: usize,
    /// Absent : ligne des titres devinée ; -1 : pas de ligne de titres ; n : ligne n.
    #[serde(default)]
    ligne_titres: Option<i64>,
    #[serde(default)]
    roles: Option<Vec<Role>>,
    #[serde(default)]
    mode: Option<ModeQuantite>,
}

fn titres(r: &Reglages) -> Option<Option<usize>> {
    r.ligne_titres.map(|n| usize::try_from(n).ok())
}

fn fichier_expire() -> ApiErreur {
    ApiErreur::invalide("Le fichier a expiré : renvoyez-le.")
}

/// Nouvel aperçu avec les choix de l'utilisateur.
pub async fn analyser(
    State(etat): State<Etat>,
    auth: Auth,
    JsonFr(r): JsonFr<Reglages>,
) -> ApiResultat<Json<Value>> {
    auth.exiger(RoleUtilisateur::Utilisateur)?;
    let f = etat.fichier_import(&r.jeton).ok_or_else(fichier_expire)?;
    reponse(
        &etat,
        &r.jeton,
        &f.nom,
        &f.feuilles,
        r.feuille,
        titres(&r),
        r.roles.clone(),
    )
    .await
}

/// Import définitif.
pub async fn appliquer(
    State(etat): State<Etat>,
    auth: Auth,
    JsonFr(r): JsonFr<Reglages>,
) -> ApiResultat<Json<scantock_core::echanges::RapportImport>> {
    let u = auth.exiger(RoleUtilisateur::Utilisateur)?;
    let f = etat.fichier_import(&r.jeton).ok_or_else(fichier_expire)?;
    let feuille = f
        .feuilles
        .get(r.feuille)
        .ok_or_else(|| ApiErreur::invalide("Feuille inconnue"))?;
    let analyse = import_fichier::analyser(feuille, titres(&r));
    let roles = r
        .roles
        .clone()
        .unwrap_or_else(|| analyse.colonnes.iter().map(|c| c.role).collect());
    let lignes = import_fichier::extraire(feuille, analyse.ligne_titres, &roles).lignes;
    if lignes.is_empty() {
        return Err(ApiErreur::invalide("Aucun article à importer"));
    }
    let mode = r.mode.unwrap_or(analyse.mode_suggere);
    let rapport = etat.base.importer_lignes(lignes, mode, Some(u)).await?;
    etat.oublier_import(&r.jeton);
    etat.diffuser(Evenement::Recharger);
    Ok(Json(rapport))
}

#[cfg(test)]
mod tests {
    use super::adresse_telechargement;

    #[test]
    fn liens_google_sheets() {
        assert_eq!(
            adresse_telechargement("https://docs.google.com/spreadsheets/d/1AbC_x-9/edit#gid=0")
                .as_deref(),
            Some("https://docs.google.com/spreadsheets/d/1AbC_x-9/export?format=xlsx")
        );
        assert_eq!(
            adresse_telechargement("https://docs.google.com/spreadsheets/d/e/2PACX-1v/pubhtml")
                .as_deref(),
            Some("https://docs.google.com/spreadsheets/d/e/2PACX-1v/pub?output=xlsx")
        );
        assert_eq!(adresse_telechargement("http://exemple.fr/a.csv"), None);
    }
}
