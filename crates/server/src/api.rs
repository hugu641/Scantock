//! Routes de l'API REST (`/api/v1`).

use std::collections::BTreeMap;

use axum::body::Bytes;
use axum::extract::{FromRequestParts, Path, Query, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};

use scantock_core::modeles::*;
use scantock_core::postes::PosteScan;
use scantock_core::Erreur;

use crate::auth::{extraire_jeton, Auth, JsonFr};
use crate::codes;
use crate::erreur::{ApiErreur, ApiResultat};
use crate::etat::{Etat, Evenement};

/// Taille maximale d'une photo de produit.
const TAILLE_MAX_PHOTO: usize = 8 * 1024 * 1024;

/// Paramètres de requête avec erreurs en français.
pub struct QueryFr<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequestParts<S> for QueryFr<T> {
    type Rejection = ApiErreur;
    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let Query(v) = Query::<T>::from_request_parts(parts, state).await?;
        Ok(QueryFr(v))
    }
}

/// Paramètre de chemin avec erreurs en français.
pub struct PathFr<T>(pub T);

impl<T: DeserializeOwned + Send, S: Send + Sync> FromRequestParts<S> for PathFr<T> {
    type Rejection = ApiErreur;
    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let Path(v) = Path::<T>::from_request_parts(parts, state).await?;
        Ok(PathFr(v))
    }
}

/// Refus : l'article est dans un emplacement que l'utilisateur ne peut pas voir.
fn hors_portee() -> ApiErreur {
    ApiErreur::new(
        StatusCode::FORBIDDEN,
        "hors_portee",
        "Cet article n'est pas dans vos emplacements",
    )
}

/// Produit, à condition que l'utilisateur ait accès à son emplacement.
pub(crate) async fn produit_autorise(
    etat: &Etat,
    u: &Utilisateur,
    id: i64,
) -> ApiResultat<Produit> {
    let p = etat.base.produit(id).await?;
    if u.peut_voir(p.emplacement_id) {
        Ok(p)
    } else {
        Err(hors_portee())
    }
}

/// Réserve une fonction (export, import) aux comptes qui voient tous les emplacements.
fn exiger_acces_complet(u: &Utilisateur) -> ApiResultat<()> {
    if u.portee().is_some() {
        return Err(ApiErreur::new(
            StatusCode::FORBIDDEN,
            "acces_limite",
            "Fonction réservée aux comptes ayant accès à tous les emplacements",
        ));
    }
    Ok(())
}

/// Pour un compte limité : l'article doit être rangé dans un de ses emplacements.
pub(crate) fn encadrer_emplacement(u: &Utilisateur, d: &mut DonneesProduit) -> ApiResultat<()> {
    if let Some(portee) = u.portee() {
        match d.emplacement_id {
            Some(id) if portee.contains(&id) => {}
            None if portee.len() == 1 => d.emplacement_id = Some(portee[0]),
            _ => return Err(ApiErreur::invalide("Choisissez un de vos emplacements")),
        }
    }
    Ok(())
}

/// Construit le routeur de l'API.
pub fn routes() -> Router<Etat> {
    Router::new()
        // Accès public
        .route("/statut", get(statut))
        .route("/derniere-release", get(derniere_release))
        .route("/installation", post(installation))
        .route("/connexion", post(connexion))
        .route("/qr/{fichier}", get(qr))
        .route("/qr.svg", get(qr_texte))
        .route("/code128/{fichier}", get(code128))
        // Scan à distance : le téléphone sert de douchette pour un PC
        .route("/scan-distant", post(creer_scan_distant))
        .route(
            "/scan-distant/{jeton}",
            get(info_scan_distant).delete(arreter_scan_distant),
        )
        .route("/scan-distant/{jeton}/code", post(envoyer_scan_distant))
        .route("/scan-distant/{jeton}/produit", get(produit_distant))
        .route(
            "/scan-distant/{jeton}/categories",
            get(categories_distantes),
        )
        .route(
            "/scan-distant/{jeton}/categorie/{id}/produits",
            get(produits_categorie_distante),
        )
        .route(
            "/scan-distant/{jeton}/referentiels",
            get(referentiels_distants),
        )
        .route(
            "/scan-distant/{jeton}/photos/{fichier}",
            get(photo_produit_distante),
        )
        .route(
            "/scan-distant/{jeton}/creation",
            post(reserver_creation_distante).delete(liberer_creation_distante),
        )
        .route(
            "/scan-distant/{jeton}/produits",
            post(creer_produit_distant),
        )
        .route(
            "/scan-distant/{jeton}/produits/{id}/codes",
            post(ajouter_code_distant),
        )
        .route(
            "/scan-distant/{jeton}/fiche",
            post(crate::fiche::fiche_distante),
        )
        .route(
            "/scan-distant/{jeton}/produits/{id}/photo",
            post(photo_distante),
        )
        .route(
            "/scan-distant/{jeton}/produits/{id}/mouvements",
            post(mouvement_distant),
        )
        // Session
        .route("/deconnexion", post(deconnexion))
        .route("/moi", get(moi))
        .route("/moi/tutoriel", get(tutoriel).put(marquer_tutoriel))
        .route("/connexion-info", get(connexion_info))
        .route("/tableau-de-bord", get(tableau_de_bord))
        // Produits
        .route("/produits", get(liste_produits).post(creer_produit))
        .route("/produits/code/{code}", get(produit_par_code))
        .route(
            "/produits/{id}",
            get(produit).put(modifier_produit).delete(supprimer_produit),
        )
        .route(
            "/produits/{id}/mouvements",
            post(mouvement).get(mouvements_produit),
        )
        .route(
            "/produits/{id}/photo",
            post(envoyer_photo).delete(supprimer_photo),
        )
        .route("/produits/{id}/codes", post(ajouter_code))
        .route("/photos/{fichier}", get(photo))
        .route("/codes/interne", post(code_interne))
        // Mouvements
        .route("/mouvements", get(liste_mouvements))
        // Référentiels
        .route("/categories", get(categories).post(creer_categorie))
        .route(
            "/categories/{id}",
            put(modifier_categorie).delete(supprimer_categorie),
        )
        .route("/emplacements", get(emplacements).post(creer_emplacement))
        .route(
            "/emplacements/{id}",
            put(modifier_emplacement).delete(supprimer_emplacement),
        )
        // Utilisateurs
        .route("/utilisateurs", get(utilisateurs).post(creer_utilisateur))
        .route(
            "/utilisateurs/{id}",
            put(modifier_utilisateur).delete(supprimer_utilisateur),
        )
        // Postes de scan : liens permanents à imprimer en QR code
        .route("/postes-scan", get(postes_scan).post(creer_poste_scan))
        .route("/postes-scan/{id}", delete(supprimer_poste_scan))
        .route("/postes-scan/{id}/renouveler", post(renouveler_poste_scan))
        // Réglages
        .route("/reglages", get(reglages).put(modifier_reglages))
        .route("/alertes/test", post(tester_alertes))
        .route("/push/cle", get(cle_push))
        .route(
            "/push/abonnement",
            post(abonner_push).delete(desabonner_push),
        )
        .route("/push/test", post(tester_push))
        .route("/previsions", get(previsions))
        .route("/recherche-code/{code}", get(recherche_code))
        .route("/ia/conseils", post(conseils_ia))
        .route("/ia/modeles", post(modeles_ia))
        .route("/ia/tester", post(tester_ia))
        .route("/ia/fiche", post(crate::fiche::fiche))
        .route(
            "/mise-a-jour",
            get(etat_mise_a_jour).post(demander_mise_a_jour),
        )
        // Échanges
        .route("/export.csv", get(export_csv))
        .route("/export.xlsx", get(export_xlsx))
        .route("/export-mouvements.csv", get(export_mouvements_csv))
        .route("/import.csv", post(import_csv))
        // Assistant d'import (Excel, LibreOffice, CSV, Google Sheets)
        .route("/livraison/lire", post(crate::livraison::lire))
        .route("/livraison/appliquer", post(crate::livraison::appliquer))
        .route("/import/fichier", post(crate::import_assistant::fichier))
        .route("/import/lien", post(crate::import_assistant::lien))
        .route("/import/analyser", post(crate::import_assistant::analyser))
        .route("/import/ia", post(crate::import_assistant::lire_ia))
        .route(
            "/import/categories",
            post(crate::import_assistant::categories_ia),
        )
        .route(
            "/import/appliquer",
            post(crate::import_assistant::appliquer),
        )
        .route("/backup", get(sauvegarde))
        .route("/sauvegardes", get(liste_sauvegardes))
        .route("/sauvegardes/{nom}", get(telecharger_sauvegarde_auto))
        .route(
            "/sauvegardes/{nom}/restaurer",
            post(restaurer_sauvegarde_auto),
        )
        .route("/restore", post(restauration))
        .fallback(route_inconnue)
}

async fn route_inconnue() -> ApiErreur {
    ApiErreur::introuvable("Route d'API inconnue")
}

// ------------------------------------------------------------------ Session

/// Informations publiques : nécessaires à l'écran de connexion.
async fn statut(State(etat): State<Etat>) -> ApiResultat<Json<Value>> {
    let utilisateurs = etat.base.utilisateurs().await?;
    let reglages = etat.base.reglages().await?;
    Ok(Json(json!({
        "application": "Scantock",
        "version": env!("CARGO_PKG_VERSION"),
        "commit": crate::maj::commit_compile(),
        "depot": crate::maj::depot(),
        "initialise": !utilisateurs.is_empty(),
        "nom_entreprise": reglages.get("nom_entreprise"),
        "logo": reglages.get("logo"),
        "utilisateurs": utilisateurs.iter().map(|u| json!({"id": u.id, "nom": u.nom, "role": u.role})).collect::<Vec<_>>(),
        "clients": etat.nombre_clients(),
    })))
}

#[derive(Deserialize)]
struct DemandeInstallation {
    nom: String,
    pin: String,
    #[serde(default)]
    nom_entreprise: Option<String>,
}

/// Création du premier administrateur (uniquement si aucun utilisateur n'existe).
async fn installation(
    State(etat): State<Etat>,
    JsonFr(d): JsonFr<DemandeInstallation>,
) -> ApiResultat<(StatusCode, Json<Value>)> {
    if etat.base.nombre_utilisateurs().await? > 0 {
        return Err(ApiErreur::new(
            StatusCode::CONFLICT,
            "deja_initialise",
            "Scantock est déjà installé",
        ));
    }
    let u = etat
        .base
        .creer_utilisateur(&DonneesUtilisateur {
            restreint: None,
            emplacements: None,
            nom: d.nom,
            pin: Some(d.pin),
            role: Role::Admin,
        })
        .await?;
    if let Some(n) = d.nom_entreprise.filter(|n| !n.trim().is_empty()) {
        let mut r = BTreeMap::new();
        r.insert("nom_entreprise".to_string(), n);
        etat.base.modifier_reglages(&r).await?;
    }
    let jeton = etat.base.ouvrir_session(u.id).await?;
    etat.diffuser(Evenement::Utilisateurs);
    Ok((
        StatusCode::CREATED,
        Json(json!({ "jeton": jeton, "utilisateur": u })),
    ))
}

#[derive(Deserialize)]
struct DemandeConnexion {
    utilisateur_id: i64,
    pin: String,
}

/// Connexion par code PIN : renvoie un jeton de session.
async fn connexion(
    State(etat): State<Etat>,
    JsonFr(d): JsonFr<DemandeConnexion>,
) -> ApiResultat<Json<Value>> {
    etat.verifier_blocage(d.utilisateur_id)?;
    match etat.base.verifier_pin(d.utilisateur_id, &d.pin).await {
        Ok(u) => {
            etat.noter_tentative(u.id, true);
            let jeton = etat.base.ouvrir_session(u.id).await?;
            // Nettoyage opportuniste des sessions expirées.
            let _ = etat.base.purger_sessions().await;
            Ok(Json(json!({ "jeton": jeton, "utilisateur": u })))
        }
        Err(Erreur::PinIncorrect) => {
            etat.noter_tentative(d.utilisateur_id, false);
            Err(Erreur::PinIncorrect.into())
        }
        Err(e) => Err(e.into()),
    }
}

async fn deconnexion(
    State(etat): State<Etat>,
    headers: HeaderMap,
    uri: Uri,
) -> ApiResultat<StatusCode> {
    if let Some(j) = extraire_jeton(&headers, &uri) {
        etat.base.fermer_session(&j).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn moi(Auth(u): Auth) -> Json<Utilisateur> {
    Json(u)
}

/// Le tutoriel interactif doit-il se lancer (nouveau compte) ?
async fn tutoriel(State(etat): State<Etat>, Auth(u): Auth) -> ApiResultat<Json<Value>> {
    Ok(Json(json!({ "vu": etat.base.tutoriel_vu(u.id).await? })))
}

#[derive(Deserialize)]
struct EtatTutoriel {
    vu: bool,
}

async fn marquer_tutoriel(
    State(etat): State<Etat>,
    Auth(u): Auth,
    JsonFr(d): JsonFr<EtatTutoriel>,
) -> ApiResultat<StatusCode> {
    etat.base.marquer_tutoriel(u.id, d.vu).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn connexion_info(State(etat): State<Etat>, _auth: Auth) -> Json<Value> {
    Json(json!(etat.connexion))
}

async fn tableau_de_bord(State(etat): State<Etat>, auth: Auth) -> ApiResultat<Json<TableauDeBord>> {
    Ok(Json(etat.base.tableau_de_bord_pour(auth.0.portee()).await?))
}

// ----------------------------------------------------------------- Produits

async fn liste_produits(
    State(etat): State<Etat>,
    auth: Auth,
    QueryFr(mut f): QueryFr<FiltreProduits>,
) -> ApiResultat<Json<Vec<Produit>>> {
    f.portee = auth.0.portee();
    Ok(Json(etat.base.produits(&f).await?))
}

async fn produit(
    State(etat): State<Etat>,
    auth: Auth,
    PathFr(id): PathFr<i64>,
) -> ApiResultat<Json<Produit>> {
    Ok(Json(produit_autorise(&etat, &auth.0, id).await?))
}

async fn produit_par_code(
    State(etat): State<Etat>,
    auth: Auth,
    PathFr(code): PathFr<String>,
) -> ApiResultat<Json<Produit>> {
    let p = etat
        .base
        .produit_par_code(&code)
        .await?
        .ok_or_else(|| ApiErreur::new(StatusCode::NOT_FOUND, "code_inconnu", "Code inconnu"))?;
    if !auth.0.peut_voir(p.emplacement_id) {
        return Err(hors_portee());
    }
    Ok(Json(p))
}

async fn creer_produit(
    State(etat): State<Etat>,
    auth: Auth,
    JsonFr(mut d): JsonFr<DonneesProduit>,
) -> ApiResultat<(StatusCode, Json<Produit>)> {
    let u = auth.exiger(Role::Utilisateur)?;
    encadrer_emplacement(u, &mut d)?;
    let p = etat.base.creer_produit(&d, Some(u)).await?;
    publier_creation(&etat, &p).await;
    Ok((StatusCode::CREATED, Json(p)))
}

/// Diffuse la création d'un article et libère les réservations de son code.
pub(crate) async fn publier_creation(etat: &Etat, p: &Produit) {
    etat.liberer_code_partout(&p.codes);
    etat.diffuser(Evenement::Produit(p.clone()));
    if p.quantite > 0.0 {
        // Le stock initial apparaît dans l'historique en direct.
        if let Ok(page) = etat
            .base
            .mouvements(&FiltreMouvements {
                produit_id: Some(p.id),
                limite: Some(1),
                ..Default::default()
            })
            .await
        {
            for m in page.mouvements {
                etat.diffuser(Evenement::Mouvement(m));
            }
        }
    }
}

async fn modifier_produit(
    State(etat): State<Etat>,
    auth: Auth,
    PathFr(id): PathFr<i64>,
    JsonFr(mut d): JsonFr<DonneesProduit>,
) -> ApiResultat<Json<Produit>> {
    let u = auth.exiger(Role::Utilisateur)?;
    produit_autorise(&etat, u, id).await?;
    encadrer_emplacement(u, &mut d)?;
    let p = etat.base.modifier_produit(id, &d).await?;
    etat.diffuser(Evenement::Produit(p.clone()));
    Ok(Json(p))
}

async fn supprimer_produit(
    State(etat): State<Etat>,
    auth: Auth,
    PathFr(id): PathFr<i64>,
) -> ApiResultat<StatusCode> {
    let u = auth.exiger(Role::Utilisateur)?;
    produit_autorise(&etat, u, id).await?;
    if let Some(photo) = etat.base.supprimer_produit(id).await? {
        let _ = tokio::fs::remove_file(etat.dossier_photos().join(photo)).await;
    }
    etat.diffuser(Evenement::ProduitSupprime { id });
    Ok(StatusCode::NO_CONTENT)
}

async fn mouvement(
    State(etat): State<Etat>,
    auth: Auth,
    PathFr(id): PathFr<i64>,
    JsonFr(d): JsonFr<DemandeMouvement>,
) -> ApiResultat<(StatusCode, Json<Value>)> {
    let u = auth.exiger(Role::Utilisateur)?;
    produit_autorise(&etat, u, id).await?;
    appliquer_mouvement(&etat, id, &d, u).await
}

/// Enregistre un mouvement, déclenche l'alerte de stock bas et diffuse en direct.
pub(crate) async fn appliquer_mouvement(
    etat: &Etat,
    id: i64,
    d: &DemandeMouvement,
    auteur: &Utilisateur,
) -> ApiResultat<(StatusCode, Json<Value>)> {
    let (m, p) = etat.base.enregistrer_mouvement(id, d, Some(auteur)).await?;
    let seuil_franchi = crate::alertes::franchit_seuil(&p, m.stock_avant);
    // Rupture : on vient de tomber à zéro (même sans seuil d'alerte configuré).
    let rupture = m.stock_avant > 0.0 && p.quantite <= 0.0;
    if seuil_franchi {
        crate::alertes::alerter_stock_bas(etat.base.clone(), p.clone());
    }
    if seuil_franchi || rupture {
        // Notification sur les appareils abonnés (même application fermée).
        crate::push::alerter(etat.base.clone(), p.clone());
        etat.diffuser(Evenement::AlerteStock {
            produit_id: p.id,
            nom: p.nom.clone(),
            quantite: p.quantite,
            seuil: p.seuil_min,
            unite: p.unite.clone(),
            rupture: p.quantite <= 0.0,
        });
    }
    etat.diffuser(Evenement::Mouvement(m.clone()));
    etat.diffuser(Evenement::Produit(p.clone()));
    Ok((
        StatusCode::CREATED,
        Json(json!({ "mouvement": m, "produit": p })),
    ))
}

async fn mouvements_produit(
    State(etat): State<Etat>,
    auth: Auth,
    PathFr(id): PathFr<i64>,
    QueryFr(mut f): QueryFr<FiltreMouvements>,
) -> ApiResultat<Json<scantock_core::mouvements::PageMouvements>> {
    produit_autorise(&etat, &auth.0, id).await?;
    f.produit_id = Some(id);
    Ok(Json(etat.base.mouvements(&f).await?))
}

async fn code_interne(State(etat): State<Etat>, auth: Auth) -> ApiResultat<Json<Value>> {
    auth.exiger(Role::Utilisateur)?;
    Ok(Json(
        json!({ "code": etat.base.prochain_code_interne().await? }),
    ))
}

/// Détecte le format d'une image d'après ses premiers octets.
fn format_image(octets: &[u8]) -> Option<&'static str> {
    if octets.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if octets.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if octets.len() > 12 && &octets[0..4] == b"RIFF" && &octets[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

async fn envoyer_photo(
    State(etat): State<Etat>,
    auth: Auth,
    PathFr(id): PathFr<i64>,
    corps: Bytes,
) -> ApiResultat<Json<Produit>> {
    let u = auth.exiger(Role::Utilisateur)?;
    produit_autorise(&etat, u, id).await?;
    Ok(Json(enregistrer_photo(&etat, id, &corps).await?))
}

/// Enregistre la photo d'un produit (contrôle du format et de la taille).
async fn enregistrer_photo(etat: &Etat, id: i64, corps: &[u8]) -> ApiResultat<Produit> {
    if corps.len() > TAILLE_MAX_PHOTO {
        return Err(ApiErreur::invalide("Photo trop volumineuse (8 Mo max.)"));
    }
    let ext = format_image(corps).ok_or_else(|| {
        ApiErreur::invalide("Format d'image non pris en charge (JPEG, PNG ou WebP)")
    })?;
    // Vérifie que le produit existe avant d'écrire le fichier.
    etat.base.produit(id).await?;
    let dossier = etat.dossier_photos();
    tokio::fs::create_dir_all(&dossier).await?;
    let nom = format!("{id}-{:08x}.{ext}", rand::random::<u32>());
    tokio::fs::write(dossier.join(&nom), corps).await?;
    if let Some(ancienne) = etat.base.definir_photo(id, Some(&nom)).await? {
        let _ = tokio::fs::remove_file(dossier.join(ancienne)).await;
    }
    let p = etat.base.produit(id).await?;
    etat.diffuser(Evenement::Produit(p.clone()));
    Ok(p)
}

async fn supprimer_photo(
    State(etat): State<Etat>,
    auth: Auth,
    PathFr(id): PathFr<i64>,
) -> ApiResultat<Json<Produit>> {
    let u = auth.exiger(Role::Utilisateur)?;
    produit_autorise(&etat, u, id).await?;
    if let Some(ancienne) = etat.base.definir_photo(id, None).await? {
        let _ = tokio::fs::remove_file(etat.dossier_photos().join(ancienne)).await;
    }
    let p = etat.base.produit(id).await?;
    etat.diffuser(Evenement::Produit(p.clone()));
    Ok(Json(p))
}

async fn photo(
    State(etat): State<Etat>,
    _auth: Auth,
    PathFr(fichier): PathFr<String>,
) -> ApiResultat<Response> {
    servir_photo(&etat, &fichier).await
}

/// Photo d'un article vue depuis le téléphone appairé.
async fn photo_produit_distante(
    State(etat): State<Etat>,
    PathFr((jeton, fichier)): PathFr<(String, String)>,
) -> ApiResultat<Response> {
    etat.appairage(&jeton).ok_or_else(appairage_expire)?;
    servir_photo(&etat, &fichier).await
}

/// Lit une photo du dossier des photos (nom de fichier strictement contrôlé).
async fn servir_photo(etat: &Etat, fichier: &str) -> ApiResultat<Response> {
    // Nom de fichier strict : aucune traversée de répertoire possible.
    if fichier.is_empty()
        || fichier.len() > 64
        || !fichier
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
        || fichier.starts_with('.')
    {
        return Err(ApiErreur::introuvable("Photo introuvable"));
    }
    let octets = tokio::fs::read(etat.dossier_photos().join(fichier))
        .await
        .map_err(|_| ApiErreur::introuvable("Photo introuvable"))?;
    let mime = mime_guess::from_path(fichier).first_or_octet_stream();
    Ok((
        [
            (header::CONTENT_TYPE, mime.to_string()),
            (
                header::CACHE_CONTROL,
                "private, max-age=31536000, immutable".to_string(),
            ),
        ],
        octets,
    )
        .into_response())
}

// --------------------------------------------------------------- Mouvements

async fn liste_mouvements(
    State(etat): State<Etat>,
    auth: Auth,
    QueryFr(mut f): QueryFr<FiltreMouvements>,
) -> ApiResultat<Json<scantock_core::mouvements::PageMouvements>> {
    f.portee = auth.0.portee();
    Ok(Json(etat.base.mouvements(&f).await?))
}

// ------------------------------------------------------------- Référentiels

async fn categories(State(etat): State<Etat>, _auth: Auth) -> ApiResultat<Json<Vec<Categorie>>> {
    Ok(Json(etat.base.categories().await?))
}

async fn creer_categorie(
    State(etat): State<Etat>,
    auth: Auth,
    JsonFr(d): JsonFr<NouvelleCategorie>,
) -> ApiResultat<(StatusCode, Json<Categorie>)> {
    auth.exiger(Role::Utilisateur)?;
    let c = etat.base.creer_categorie(&d).await?;
    etat.diffuser(Evenement::Referentiels);
    Ok((StatusCode::CREATED, Json(c)))
}

async fn modifier_categorie(
    State(etat): State<Etat>,
    auth: Auth,
    PathFr(id): PathFr<i64>,
    JsonFr(d): JsonFr<NouvelleCategorie>,
) -> ApiResultat<Json<Categorie>> {
    auth.exiger(Role::Utilisateur)?;
    let c = etat.base.modifier_categorie(id, &d).await?;
    etat.diffuser(Evenement::Referentiels);
    Ok(Json(c))
}

async fn supprimer_categorie(
    State(etat): State<Etat>,
    auth: Auth,
    PathFr(id): PathFr<i64>,
) -> ApiResultat<StatusCode> {
    auth.exiger(Role::Admin)?;
    etat.base.supprimer_categorie(id).await?;
    etat.diffuser(Evenement::Referentiels);
    Ok(StatusCode::NO_CONTENT)
}

async fn emplacements(State(etat): State<Etat>, auth: Auth) -> ApiResultat<Json<Vec<Emplacement>>> {
    let mut liste = etat.base.emplacements().await?;
    // Un compte limité ne voit que ses emplacements.
    if let Some(portee) = auth.0.portee() {
        liste.retain(|e| portee.contains(&e.id));
    }
    Ok(Json(liste))
}

async fn creer_emplacement(
    State(etat): State<Etat>,
    auth: Auth,
    JsonFr(d): JsonFr<NouvelEmplacement>,
) -> ApiResultat<(StatusCode, Json<Emplacement>)> {
    let u = auth.exiger(Role::Utilisateur)?;
    exiger_acces_complet(u)?;
    let e = etat.base.creer_emplacement(&d).await?;
    etat.diffuser(Evenement::Referentiels);
    Ok((StatusCode::CREATED, Json(e)))
}

async fn modifier_emplacement(
    State(etat): State<Etat>,
    auth: Auth,
    PathFr(id): PathFr<i64>,
    JsonFr(d): JsonFr<NouvelEmplacement>,
) -> ApiResultat<Json<Emplacement>> {
    let u = auth.exiger(Role::Utilisateur)?;
    exiger_acces_complet(u)?;
    let e = etat.base.modifier_emplacement(id, &d).await?;
    etat.diffuser(Evenement::Referentiels);
    Ok(Json(e))
}

async fn supprimer_emplacement(
    State(etat): State<Etat>,
    auth: Auth,
    PathFr(id): PathFr<i64>,
) -> ApiResultat<StatusCode> {
    auth.exiger(Role::Admin)?;
    etat.base.supprimer_emplacement(id).await?;
    etat.diffuser(Evenement::Referentiels);
    Ok(StatusCode::NO_CONTENT)
}

// ------------------------------------------------------------- Utilisateurs

async fn utilisateurs(State(etat): State<Etat>, auth: Auth) -> ApiResultat<Json<Vec<Utilisateur>>> {
    auth.exiger(Role::Admin)?;
    Ok(Json(etat.base.utilisateurs().await?))
}

async fn creer_utilisateur(
    State(etat): State<Etat>,
    auth: Auth,
    JsonFr(d): JsonFr<DonneesUtilisateur>,
) -> ApiResultat<(StatusCode, Json<Utilisateur>)> {
    auth.exiger(Role::Admin)?;
    let u = etat.base.creer_utilisateur(&d).await?;
    etat.diffuser(Evenement::Utilisateurs);
    Ok((StatusCode::CREATED, Json(u)))
}

async fn modifier_utilisateur(
    State(etat): State<Etat>,
    auth: Auth,
    PathFr(id): PathFr<i64>,
    JsonFr(d): JsonFr<DonneesUtilisateur>,
) -> ApiResultat<Json<Utilisateur>> {
    auth.exiger(Role::Admin)?;
    let u = etat.base.modifier_utilisateur(id, &d).await?;
    etat.recharger_postes().await?;
    etat.diffuser(Evenement::Utilisateurs);
    Ok(Json(u))
}

async fn supprimer_utilisateur(
    State(etat): State<Etat>,
    auth: Auth,
    PathFr(id): PathFr<i64>,
) -> ApiResultat<StatusCode> {
    let moi = auth.exiger(Role::Admin)?;
    if moi.id == id {
        return Err(ApiErreur::invalide(
            "Vous ne pouvez pas supprimer votre propre compte",
        ));
    }
    etat.base.supprimer_utilisateur(id).await?;
    etat.recharger_postes().await?;
    etat.diffuser(Evenement::Utilisateurs);
    Ok(StatusCode::NO_CONTENT)
}

// ----------------------------------------------------------------- Réglages

/// Clés secrètes : jamais renvoyées en clair.
const CLES_SECRETES: &[&str] = &[
    "smtp_mot_de_passe",
    "alerte_ntfy_jeton",
    "ia_cle",
    "web_cle",
];

/// Réglages visibles par un utilisateur : la configuration des alertes est réservée
/// aux administrateurs, et les secrets sont masqués.
fn reglages_visibles(mut r: BTreeMap<String, String>, admin: bool) -> BTreeMap<String, String> {
    // La clé privée des notifications push ne sort jamais du serveur.
    r.retain(|k, _| !k.starts_with("push_vapid"));
    if !admin {
        r.retain(|k, _| {
            !k.starts_with("smtp_") && !k.starts_with("alerte_") && !k.starts_with("ia_")
        });
    }
    for k in CLES_SECRETES {
        if let Some(v) = r.get_mut(*k) {
            if !v.is_empty() {
                *v = crate::alertes::MASQUE.to_string();
            }
        }
    }
    r
}

async fn reglages(
    State(etat): State<Etat>,
    auth: Auth,
) -> ApiResultat<Json<BTreeMap<String, String>>> {
    let admin = auth.0.role == Role::Admin;
    Ok(Json(reglages_visibles(etat.base.reglages().await?, admin)))
}

async fn modifier_reglages(
    State(etat): State<Etat>,
    auth: Auth,
    JsonFr(mut r): JsonFr<BTreeMap<String, String>>,
) -> ApiResultat<Json<BTreeMap<String, String>>> {
    auth.exiger(Role::Admin)?;
    // Secret renvoyé masqué tel quel : on garde la valeur actuelle.
    r.retain(|k, v| {
        !(CLES_SECRETES.contains(&k.as_str()) && v == crate::alertes::MASQUE)
            && !k.starts_with("push_vapid")
    });
    etat.base.modifier_reglages(&r).await?;
    etat.diffuser(Evenement::Reglages);
    Ok(Json(reglages_visibles(etat.base.reglages().await?, true)))
}

// ------------------------------------------------------ Prévisions et IA

/// Consommation estimée de chaque article (limitée aux emplacements autorisés).
/// Suggestion de fiche pour un code-barres inconnu (bases ouvertes). Désactivable.
async fn recherche_code(
    State(etat): State<Etat>,
    auth: Auth,
    PathFr(code): PathFr<String>,
) -> ApiResultat<Json<Value>> {
    auth.exiger(Role::Utilisateur)?;
    let actif = etat
        .base
        .reglages()
        .await?
        .get("recherche_code")
        .is_none_or(|v| v != "0");
    if !actif {
        return Ok(Json(json!({ "suggestion": null })));
    }
    let s = crate::recherche::chercher(code.trim()).await;
    Ok(Json(json!({ "suggestion": s })))
}

async fn previsions(
    State(etat): State<Etat>,
    auth: Auth,
) -> ApiResultat<Json<Vec<scantock_core::previsions::Prevision>>> {
    Ok(Json(etat.base.previsions(auth.0.portee()).await?))
}

/// Conseils rédigés par l'IA configurée par l'administrateur (facultatif).
async fn conseils_ia(State(etat): State<Etat>, auth: Auth) -> ApiResultat<Json<Value>> {
    let liste = etat.base.previsions(auth.0.portee()).await?;
    let texte = crate::ia::conseils(&etat.base, &liste)
        .await
        .map_err(|e| ApiErreur::new(StatusCode::BAD_GATEWAY, "ia", &e))?;
    Ok(Json(json!({ "conseils": texte })))
}

/// Essai réel de l'IA configurée.
async fn tester_ia(State(etat): State<Etat>, auth: Auth) -> ApiResultat<Json<Value>> {
    auth.exiger(Role::Admin)?;
    let (modele, reponse) = crate::ia::tester(&etat.base)
        .await
        .map_err(|e| ApiErreur::new(StatusCode::BAD_GATEWAY, "ia", &e))?;
    etat.diffuser(Evenement::Reglages);
    Ok(Json(json!({ "modele": modele, "reponse": reponse })))
}

#[derive(serde::Deserialize)]
struct DemandeModeles {
    url: String,
    #[serde(default)]
    cle: Option<String>,
    /// Modèle souhaité (oriente la recommandation).
    #[serde(default)]
    modele: Option<String>,
}

/// Modèles réellement proposés par le service d'IA, et celui qui est recommandé.
async fn modeles_ia(
    State(etat): State<Etat>,
    auth: Auth,
    JsonFr(d): JsonFr<DemandeModeles>,
) -> ApiResultat<Json<Value>> {
    auth.exiger(Role::Admin)?;
    let url = d.url.trim().trim_end_matches('/').to_string();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(ApiErreur::invalide("Adresse du service invalide"));
    }
    // Clé masquée ou absente : la clé enregistrée, seulement pour le même service.
    let cle = match d
        .cle
        .filter(|c| !c.is_empty() && c != crate::alertes::MASQUE)
    {
        Some(c) => Some(c),
        None => {
            let r = etat.base.reglages().await?;
            let hote = |u: &str| {
                url::Url::parse(u)
                    .ok()
                    .and_then(|x| x.host_str().map(String::from))
            };
            let enregistree = r.get("ia_url").map(String::as_str).unwrap_or("");
            if hote(enregistree).is_some() && hote(enregistree) == hote(&url) {
                r.get("ia_cle").cloned().filter(|c| !c.is_empty())
            } else {
                None
            }
        }
    };
    let modeles = crate::ia::lister_modeles(&url, cle.as_deref())
        .await
        .map_err(|e| ApiErreur::new(StatusCode::BAD_GATEWAY, "ia", &e))?;
    let voulu = d.modele.unwrap_or_default();
    let recommande = crate::ia::meilleur_modele(&url, voulu.trim(), &modeles);
    Ok(Json(
        json!({ "modeles": modeles, "recommande": recommande }),
    ))
}

// ------------------------------------------------------ Notifications push

/// Clé publique VAPID : nécessaire au navigateur pour s'abonner.
async fn cle_push(State(etat): State<Etat>, _auth: Auth) -> ApiResultat<Json<Value>> {
    let cle = crate::push::cle_publique(&etat.base)
        .await
        .map_err(|e| ApiErreur::new(StatusCode::INTERNAL_SERVER_ERROR, "push", &e))?;
    Ok(Json(json!({ "cle": cle })))
}

#[derive(serde::Deserialize)]
struct ClesAbonnement {
    p256dh: String,
    auth: String,
}

/// Abonnement tel que renvoyé par `PushSubscription.toJSON()`.
#[derive(serde::Deserialize)]
struct DemandeAbonnement {
    endpoint: String,
    keys: Option<ClesAbonnement>,
}

async fn abonner_push(
    State(etat): State<Etat>,
    auth: Auth,
    JsonFr(d): JsonFr<DemandeAbonnement>,
) -> ApiResultat<StatusCode> {
    let k = d
        .keys
        .ok_or_else(|| ApiErreur::invalide("Clés d'abonnement manquantes"))?;
    etat.base
        .ajouter_abonnement_push(auth.0.id, &d.endpoint, &k.p256dh, &k.auth)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn desabonner_push(
    State(etat): State<Etat>,
    auth: Auth,
    JsonFr(d): JsonFr<DemandeAbonnement>,
) -> ApiResultat<StatusCode> {
    // Seul le propriétaire de l'abonnement peut le retirer.
    let siens = etat.base.abonnements_push_de(auth.0.id).await?;
    if siens.iter().any(|a| a.endpoint == d.endpoint) {
        etat.base.supprimer_abonnement_push(&d.endpoint).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Envoie une notification de test aux appareils de l'utilisateur.
async fn tester_push(State(etat): State<Etat>, auth: Auth) -> ApiResultat<Json<Value>> {
    let siens = etat.base.abonnements_push_de(auth.0.id).await?;
    if siens.is_empty() {
        return Err(ApiErreur::invalide(
            "Aucun appareil abonné : activez d'abord les notifications sur cet appareil",
        ));
    }
    let envoyes = crate::push::envoyer_a(
        &etat.base,
        &siens,
        json!({
            "titre": "Scantock : test",
            "corps": "Les alertes de stock arriveront ici, même application fermée. 📦",
            "url": "#/manque",
            "tag": "test",
        }),
    )
    .await;
    Ok(Json(json!({ "envoyes": envoyes })))
}

/// Envoie une alerte de test sur les canaux configurés.
async fn tester_alertes(State(etat): State<Etat>, auth: Auth) -> ApiResultat<Json<Value>> {
    auth.exiger(Role::Admin)?;
    let r = crate::alertes::envoyer(
        &etat.base,
        "Test des alertes Scantock",
        "Les alertes de stock bas arriveront ici. 📦",
        false,
    )
    .await;
    if !r.configure() {
        return Err(ApiErreur::invalide(
            "Aucun canal d'alerte configuré (ntfy ou e-mail)",
        ));
    }
    let texte = |x: &Option<Result<(), String>>| match x {
        None => Value::Null,
        Some(Ok(())) => json!("ok"),
        Some(Err(e)) => json!(e),
    };
    Ok(Json(
        json!({ "ntfy": texte(&r.ntfy), "email": texte(&r.email) }),
    ))
}

// ------------------------------------------------------------ Codes visuels

#[derive(Deserialize)]
struct OptionsCode {
    #[serde(default)]
    taille: Option<u32>,
    #[serde(default)]
    texte: Option<String>,
}

/// Réponse SVG mise en cache (le contenu ne dépend que de l'URL).
fn reponse_svg(svg: String) -> Response {
    (
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("image/svg+xml"),
            ),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=86400"),
            ),
        ],
        svg,
    )
        .into_response()
}

/// Retire l'extension `.svg` d'un nom de fichier demandé.
fn sans_svg(fichier: &str) -> &str {
    fichier.strip_suffix(".svg").unwrap_or(fichier)
}

async fn qr(
    PathFr(fichier): PathFr<String>,
    QueryFr(o): QueryFr<OptionsCode>,
) -> ApiResultat<Response> {
    let taille = o.taille.unwrap_or(200).clamp(50, 1000);
    let svg = codes::qr_svg(sans_svg(&fichier), taille).map_err(ApiErreur::invalide)?;
    Ok(reponse_svg(svg))
}

async fn qr_texte(QueryFr(o): QueryFr<OptionsCode>) -> ApiResultat<Response> {
    let texte = o
        .texte
        .filter(|t| !t.is_empty())
        .ok_or_else(|| ApiErreur::invalide("Paramètre « texte » manquant"))?;
    let taille = o.taille.unwrap_or(200).clamp(50, 1000);
    let svg = codes::qr_svg(&texte, taille).map_err(ApiErreur::invalide)?;
    Ok(reponse_svg(svg))
}

async fn code128(
    PathFr(fichier): PathFr<String>,
    QueryFr(o): QueryFr<OptionsCode>,
) -> ApiResultat<Response> {
    // `?texte=0` masque le texte lisible sous les barres.
    let avec_texte = o.texte.as_deref() != Some("0");
    let svg = codes::code128_svg(sans_svg(&fichier), avec_texte).map_err(ApiErreur::invalide)?;
    Ok(reponse_svg(svg))
}

// ------------------------------------------------------------------ Échanges

/// Réponse en téléchargement de fichier.
fn telechargement(contenu: impl Into<axum::body::Body>, mime: &str, nom: &str) -> Response {
    let mut h = HeaderMap::new();
    if let Ok(v) = HeaderValue::from_str(mime) {
        h.insert(header::CONTENT_TYPE, v);
    }
    if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename=\"{nom}\"")) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    (h, contenu.into()).into_response()
}

fn horodatage() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M").to_string()
}

async fn export_csv(State(etat): State<Etat>, auth: Auth) -> ApiResultat<Response> {
    exiger_acces_complet(&auth.0)?;
    let csv = etat.base.exporter_produits_csv().await?;
    Ok(telechargement(
        csv,
        "text/csv; charset=utf-8",
        &format!("scantock-produits-{}.csv", horodatage()),
    ))
}

async fn export_xlsx(State(etat): State<Etat>, auth: Auth) -> ApiResultat<Response> {
    exiger_acces_complet(&auth.0)?;
    let octets = etat.base.exporter_classeur().await?;
    Ok(telechargement(
        octets,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        &format!("scantock-stock-{}.xlsx", horodatage()),
    ))
}

async fn export_mouvements_csv(
    State(etat): State<Etat>,
    auth: Auth,
    QueryFr(f): QueryFr<FiltreMouvements>,
) -> ApiResultat<Response> {
    exiger_acces_complet(&auth.0)?;
    let csv = etat.base.exporter_mouvements_csv(&f).await?;
    Ok(telechargement(
        csv,
        "text/csv; charset=utf-8",
        &format!("scantock-mouvements-{}.csv", horodatage()),
    ))
}

/// Décode un fichier texte : UTF-8, sinon Windows-1252 (CSV « ANSI » d'Excel).
pub fn decoder_texte(octets: &[u8]) -> String {
    match std::str::from_utf8(octets) {
        Ok(s) => s.to_string(),
        Err(_) => octets
            .iter()
            .map(|&b| match b {
                0x80 => '€',
                0x8C => 'Œ',
                0x9C => 'œ',
                0x92 => '\'',
                0x96 => '–',
                0x97 => '—',
                0x9F => 'Ÿ',
                b => char::from(b),
            })
            .collect(),
    }
}

async fn import_csv(
    State(etat): State<Etat>,
    auth: Auth,
    corps: Bytes,
) -> ApiResultat<Json<scantock_core::echanges::RapportImport>> {
    let u = auth.exiger(Role::Utilisateur)?;
    exiger_acces_complet(u)?;
    if corps.is_empty() {
        return Err(ApiErreur::invalide("Fichier CSV vide"));
    }
    let texte = decoder_texte(&corps);
    let rapport = etat.base.importer_produits_csv(&texte, Some(u)).await?;
    etat.diffuser(Evenement::Recharger);
    Ok(Json(rapport))
}

async fn sauvegarde(State(etat): State<Etat>, auth: Auth) -> ApiResultat<Response> {
    auth.exiger(Role::Admin)?;
    let temp = tempfile::Builder::new()
        .prefix("sauvegarde-")
        .suffix(".db")
        .tempfile_in(&etat.dossier_donnees)?;
    let chemin = temp.path().to_path_buf();
    // `VACUUM INTO` refuse d'écraser un fichier existant : on libère le nom.
    drop(temp);
    etat.base.sauvegarder(&chemin).await?;
    let octets = tokio::fs::read(&chemin).await;
    let _ = tokio::fs::remove_file(&chemin).await;
    Ok(telechargement(
        octets?,
        "application/vnd.sqlite3",
        &format!("scantock-sauvegarde-{}.db", horodatage()),
    ))
}

/// Sauvegardes automatiques disponibles (administrateur).
async fn liste_sauvegardes(State(etat): State<Etat>, auth: Auth) -> ApiResultat<Json<Value>> {
    auth.exiger(Role::Admin)?;
    let dossier = crate::sauvegardes::dossier(&etat.dossier_donnees);
    let dossier = std::fs::canonicalize(&dossier).unwrap_or_else(|_| {
        std::env::current_dir()
            .map(|d| d.join(&dossier))
            .unwrap_or(dossier)
    });
    Ok(Json(json!({
        "dossier": dossier.to_string_lossy(),
        "sauvegardes": crate::sauvegardes::lister(&etat.dossier_donnees),
    })))
}

/// Télécharge une sauvegarde automatique (administrateur).
async fn telecharger_sauvegarde_auto(
    State(etat): State<Etat>,
    auth: Auth,
    PathFr(nom): PathFr<String>,
) -> ApiResultat<Response> {
    auth.exiger(Role::Admin)?;
    if !crate::sauvegardes::nom_valide(&nom) {
        return Err(ApiErreur::invalide("Nom de sauvegarde invalide"));
    }
    let chemin = crate::sauvegardes::dossier(&etat.dossier_donnees).join(&nom);
    let octets = tokio::fs::read(&chemin).await.map_err(|_| {
        ApiErreur::new(
            StatusCode::NOT_FOUND,
            "introuvable",
            "Cette sauvegarde n'existe plus",
        )
    })?;
    Ok(telechargement(
        octets,
        "application/vnd.sqlite3",
        &format!("scantock-{nom}"),
    ))
}

/// Remet la base dans l'état d'une sauvegarde automatique. L'état actuel est d'abord
/// gardé dans `avant-restauration.db`, pour pouvoir revenir en arrière.
async fn restaurer_sauvegarde_auto(
    State(etat): State<Etat>,
    auth: Auth,
    PathFr(nom): PathFr<String>,
) -> ApiResultat<Json<Value>> {
    auth.exiger(Role::Admin)?;
    if !crate::sauvegardes::nom_valide(&nom) {
        return Err(ApiErreur::invalide("Nom de sauvegarde invalide"));
    }
    let dir = crate::sauvegardes::dossier(&etat.dossier_donnees);
    let source = dir.join(&nom);
    if !source.is_file() {
        return Err(ApiErreur::new(
            StatusCode::NOT_FOUND,
            "introuvable",
            "Cette sauvegarde n'existe plus",
        ));
    }
    let filet = dir.join("avant-restauration.db");
    let _ = tokio::fs::remove_file(&filet).await;
    etat.base.sauvegarder(&filet).await?;
    // On restaure depuis une copie : le fichier de la sauvegarde reste intact.
    let temp = tempfile::Builder::new()
        .prefix("restauration-")
        .suffix(".db")
        .tempfile_in(&etat.dossier_donnees)?;
    tokio::fs::copy(&source, temp.path()).await?;
    etat.base.restaurer(temp.path()).await?;
    etat.recharger_postes().await?;
    etat.diffuser(Evenement::Recharger);
    Ok(Json(
        json!({ "message": "Restauration terminée, reconnectez-vous" }),
    ))
}

async fn restauration(
    State(etat): State<Etat>,
    auth: Auth,
    corps: Bytes,
) -> ApiResultat<Json<Value>> {
    auth.exiger(Role::Admin)?;
    if !corps.starts_with(b"SQLite format 3\0") {
        return Err(ApiErreur::invalide(
            "Ce fichier n'est pas une sauvegarde Scantock valide",
        ));
    }
    let temp = tempfile::Builder::new()
        .prefix("restauration-")
        .suffix(".db")
        .tempfile_in(&etat.dossier_donnees)?;
    tokio::fs::write(temp.path(), &corps).await?;
    etat.base.restaurer(temp.path()).await?;
    etat.recharger_postes().await?;
    etat.diffuser(Evenement::Recharger);
    Ok(Json(
        json!({ "message": "Restauration terminée, reconnectez-vous" }),
    ))
}

// ------------------------------------------------------- Scan à distance

/// Le PC demande un lien d'appairage à afficher en QR code pour le téléphone.
async fn creer_scan_distant(State(etat): State<Etat>, Auth(u): Auth) -> ApiResultat<Json<Value>> {
    let (jeton, session) = etat.creer_appairage(&u)?;
    let urls: Vec<String> = etat
        .connexion
        .adresses
        .iter()
        .map(|a| format!("{}/#/telecommande/{jeton}", a.url))
        .collect();
    Ok(Json(
        json!({ "jeton": jeton, "session": session, "urls": urls }),
    ))
}

/// Erreur commune : lien expiré ou inconnu.
pub(crate) fn appairage_expire() -> ApiErreur {
    ApiErreur::new(
        StatusCode::NOT_FOUND,
        "appairage_expire",
        "Ce lien a expiré ou a été supprimé. Rescannez le QR code affiché sur le PC ou le QR du poste de scan.",
    )
}

/// Le téléphone ouvre le lien (public : le jeton secret fait office d'autorisation,
/// limitée à l'envoi de codes vers ce PC).
async fn info_scan_distant(
    State(etat): State<Etat>,
    PathFr(jeton): PathFr<String>,
) -> ApiResultat<Json<Value>> {
    let a = etat.appairage(&jeton).ok_or_else(appairage_expire)?;
    let reglages = etat.base.reglages().await?;
    etat.diffuser(Evenement::TelephoneConnecte {
        session: a.session.clone(),
    });
    Ok(Json(json!({
        "utilisateur": a.utilisateur,
        "nom_entreprise": reglages.get("nom_entreprise"),
        "peut_creer": a.peut_creer,
        "poste": a.poste,
    })))
}

#[derive(Deserialize)]
struct CodeDistant {
    code: String,
    /// Faux : l'action est choisie sur le téléphone, le PC n'applique pas la sienne.
    #[serde(default = "vrai")]
    appliquer: bool,
}

fn vrai() -> bool {
    true
}

/// Le téléphone envoie un code scanné au PC.
async fn envoyer_scan_distant(
    State(etat): State<Etat>,
    PathFr(jeton): PathFr<String>,
    JsonFr(c): JsonFr<CodeDistant>,
) -> ApiResultat<Json<Value>> {
    let a = etat.appairage(&jeton).ok_or_else(appairage_expire)?;
    let code = scantock_core::base::nettoyer_code(&c.code);
    if code.is_empty() || code.chars().count() > 200 {
        return Err(ApiErreur::invalide("Code invalide"));
    }
    etat.diffuser(Evenement::ScanDistant {
        session: a.session,
        code: code.clone(),
        appliquer: c.appliquer,
    });
    // Le téléphone affiche directement l'article (ou propose de le créer).
    let produit = etat.base.produit_par_code(&code).await?;
    let creation = etat.creation_en_cours(&jeton, &code);
    Ok(Json(
        json!({ "code": code, "produit": produit, "creation": creation }),
    ))
}

#[derive(Deserialize)]
struct ParamCode {
    code: String,
}

/// État d'un code pour le téléphone : article (s'il existe) et création en cours.
async fn produit_distant(
    State(etat): State<Etat>,
    PathFr(jeton): PathFr<String>,
    QueryFr(q): QueryFr<ParamCode>,
) -> ApiResultat<Json<Value>> {
    let a = etat.appairage(&jeton).ok_or_else(appairage_expire)?;
    let proprietaire = etat.base.utilisateur(a.utilisateur_id).await?;
    let produit = etat
        .base
        .produit_par_code(&q.code)
        .await?
        .filter(|p| proprietaire.peut_voir(p.emplacement_id));
    let creation = etat.creation_en_cours(&jeton, &q.code);
    Ok(Json(
        json!({ "code": q.code, "produit": produit, "creation": creation }),
    ))
}

/// Liste des catégories (pour le choix depuis la télécommande / le poste de scan).
async fn categories_distantes(
    State(etat): State<Etat>,
    PathFr(jeton): PathFr<String>,
) -> ApiResultat<Json<Value>> {
    etat.appairage(&jeton).ok_or_else(appairage_expire)?;
    Ok(Json(json!(etat.base.categories().await?)))
}

/// Articles d'une catégorie, pour la liste affichée après avoir scanné un QR de catégorie.
async fn produits_categorie_distante(
    State(etat): State<Etat>,
    PathFr((jeton, id)): PathFr<(String, i64)>,
) -> ApiResultat<Json<Value>> {
    let a = etat.appairage(&jeton).ok_or_else(appairage_expire)?;
    let proprietaire = etat.base.utilisateur(a.utilisateur_id).await?;
    let categorie = etat
        .base
        .categories()
        .await?
        .into_iter()
        .find(|c| c.id == id)
        .ok_or_else(|| ApiErreur::introuvable("Catégorie introuvable"))?;
    let produits = etat
        .base
        .produits(&scantock_core::modeles::FiltreProduits {
            categorie_id: Some(id),
            tri: Some("nom".into()),
            portee: proprietaire.portee(),
            ..Default::default()
        })
        .await?;
    Ok(Json(
        json!({ "categorie": categorie, "produits": produits }),
    ))
}

/// Listes nécessaires au formulaire de création sur le téléphone.
async fn referentiels_distants(
    State(etat): State<Etat>,
    PathFr(jeton): PathFr<String>,
) -> ApiResultat<Json<Value>> {
    etat.appairage(&jeton).ok_or_else(appairage_expire)?;
    let reglages = etat.base.reglages().await?;
    Ok(Json(json!({
        "categories": etat.base.categories().await?,
        "emplacements": etat.base.emplacements().await?,
        "unites": reglages.get("unites"),
    })))
}

#[derive(Deserialize)]
struct Reservation {
    code: String,
    /// « telephone » ou « pc ».
    ou: String,
}

/// Réserve la création d'un article inconnu (téléphone ou PC, jamais les deux).
async fn reserver_creation_distante(
    State(etat): State<Etat>,
    PathFr(jeton): PathFr<String>,
    JsonFr(r): JsonFr<Reservation>,
) -> ApiResultat<StatusCode> {
    let a = etat.appairage(&jeton).ok_or_else(appairage_expire)?;
    if r.ou != "telephone" && r.ou != "pc" {
        return Err(ApiErreur::invalide("Appareil inconnu"));
    }
    if r.ou == "telephone" && !a.peut_creer {
        return Err(Erreur::Interdit.into());
    }
    if etat.base.produit_par_code(&r.code).await?.is_some() {
        return Err(ApiErreur::new(
            StatusCode::CONFLICT,
            "deja_cree",
            "Cet article vient d'être créé",
        ));
    }
    etat.reserver_creation(&jeton, &r.code, &r.ou)?;
    etat.diffuser(Evenement::CreationDistante {
        session: a.session,
        code: r.code,
        ou: Some(r.ou),
    });
    Ok(StatusCode::NO_CONTENT)
}

/// Abandon de la création (« Non », « Annuler »).
async fn liberer_creation_distante(
    State(etat): State<Etat>,
    PathFr(jeton): PathFr<String>,
    QueryFr(q): QueryFr<ParamCode>,
) -> ApiResultat<StatusCode> {
    let a = etat.appairage(&jeton).ok_or_else(appairage_expire)?;
    etat.liberer_creation(&jeton, &q.code);
    etat.diffuser(Evenement::CreationDistante {
        session: a.session,
        code: q.code,
        ou: None,
    });
    Ok(StatusCode::NO_CONTENT)
}

/// Création d'un article depuis le téléphone (au nom de l'utilisateur du PC).
async fn creer_produit_distant(
    State(etat): State<Etat>,
    PathFr(jeton): PathFr<String>,
    JsonFr(mut d): JsonFr<DonneesProduit>,
) -> ApiResultat<(StatusCode, Json<Produit>)> {
    let a = etat.appairage(&jeton).ok_or_else(appairage_expire)?;
    if !a.peut_creer {
        return Err(Erreur::Interdit.into());
    }
    if let Some(code) = d.code.as_deref() {
        if etat.creation_en_cours(&jeton, code).as_deref() == Some("pc") {
            return Err(ApiErreur::new(
                StatusCode::CONFLICT,
                "creation_pc",
                "Création déjà en cours sur le PC",
            ));
        }
    }
    let auteur = etat.base.utilisateur(a.utilisateur_id).await?;
    encadrer_emplacement(&auteur, &mut d)?;
    let p = etat.base.creer_produit(&d, Some(&auteur)).await?;
    publier_creation(&etat, &p).await;
    Ok((StatusCode::CREATED, Json(p)))
}

/// Photo prise par le téléphone pour un article qu'il vient de créer.
async fn photo_distante(
    State(etat): State<Etat>,
    PathFr((jeton, id)): PathFr<(String, i64)>,
    corps: Bytes,
) -> ApiResultat<Json<Produit>> {
    let a = etat.appairage(&jeton).ok_or_else(appairage_expire)?;
    if !a.peut_creer {
        return Err(Erreur::Interdit.into());
    }
    let auteur = etat.base.utilisateur(a.utilisateur_id).await?;
    produit_autorise(&etat, &auteur, id).await?;
    Ok(Json(enregistrer_photo(&etat, id, &corps).await?))
}

/// Le PC met fin à l'appairage.
async fn arreter_scan_distant(
    State(etat): State<Etat>,
    _auth: Auth,
    PathFr(jeton): PathFr<String>,
) -> StatusCode {
    etat.supprimer_appairage(&jeton);
    StatusCode::NO_CONTENT
}

#[derive(serde::Deserialize)]
struct NouveauCode {
    code: String,
}

/// Ajoute un code à un article existant (au lieu d'en créer un doublon).
async fn ajouter_code(
    State(etat): State<Etat>,
    auth: Auth,
    PathFr(id): PathFr<i64>,
    JsonFr(d): JsonFr<NouveauCode>,
) -> ApiResultat<Json<Produit>> {
    let u = auth.exiger(Role::Utilisateur)?;
    produit_autorise(&etat, u, id).await?;
    let p = etat.base.ajouter_code(id, &d.code).await?;
    etat.diffuser(Evenement::Produit(p.clone()));
    Ok(Json(p))
}

/// Même chose depuis le téléphone (poste de scan ou téléphone relié).
async fn ajouter_code_distant(
    State(etat): State<Etat>,
    PathFr((jeton, id)): PathFr<(String, i64)>,
    JsonFr(d): JsonFr<NouveauCode>,
) -> ApiResultat<Json<Produit>> {
    let a = etat.appairage(&jeton).ok_or_else(appairage_expire)?;
    if !a.peut_creer {
        return Err(Erreur::Interdit.into());
    }
    let auteur = etat.base.utilisateur(a.utilisateur_id).await?;
    if auteur.role < Role::Utilisateur {
        return Err(Erreur::Interdit.into());
    }
    produit_autorise(&etat, &auteur, id).await?;
    let p = etat.base.ajouter_code(id, &d.code).await?;
    etat.diffuser(Evenement::Produit(p.clone()));
    Ok(Json(p))
}

/// Ajout / retrait décidé sur le téléphone (au nom de l'utilisateur du PC).
async fn mouvement_distant(
    State(etat): State<Etat>,
    PathFr((jeton, id)): PathFr<(String, i64)>,
    JsonFr(d): JsonFr<DemandeMouvement>,
) -> ApiResultat<(StatusCode, Json<Value>)> {
    let a = etat.appairage(&jeton).ok_or_else(appairage_expire)?;
    if !a.peut_creer {
        return Err(Erreur::Interdit.into());
    }
    let auteur = etat.base.utilisateur(a.utilisateur_id).await?;
    if auteur.role < Role::Utilisateur {
        return Err(Erreur::Interdit.into());
    }
    produit_autorise(&etat, &auteur, id).await?;
    appliquer_mouvement(&etat, id, &d, &auteur).await
}

// ------------------------------------------------------- Postes de scan

/// Poste de scan avec ses liens (une URL par adresse du serveur).
fn poste_json(etat: &Etat, p: &PosteScan) -> Value {
    let urls: Vec<String> = etat
        .connexion
        .adresses
        .iter()
        .map(|a| format!("{}/#/telecommande/{}", a.url, p.jeton))
        .collect();
    json!({
        "id": p.id,
        "nom": p.nom,
        "utilisateur_id": p.utilisateur_id,
        "utilisateur": p.utilisateur,
        "cree_le": p.cree_le,
        "jeton": p.jeton,
        "urls": urls,
    })
}

async fn postes_scan(State(etat): State<Etat>, auth: Auth) -> ApiResultat<Json<Value>> {
    auth.exiger(Role::Admin)?;
    let postes = etat.base.postes_scan().await?;
    Ok(Json(Value::Array(
        postes.iter().map(|p| poste_json(&etat, p)).collect(),
    )))
}

#[derive(Deserialize)]
struct NouveauPoste {
    nom: String,
    /// Utilisateur au nom duquel les mouvements sont faits (par défaut : soi-même).
    utilisateur_id: Option<i64>,
}

async fn creer_poste_scan(
    State(etat): State<Etat>,
    auth: Auth,
    JsonFr(d): JsonFr<NouveauPoste>,
) -> ApiResultat<(StatusCode, Json<Value>)> {
    let moi = auth.exiger(Role::Admin)?;
    let p = etat
        .base
        .creer_poste_scan(&d.nom, d.utilisateur_id.unwrap_or(moi.id))
        .await?;
    etat.recharger_postes().await?;
    Ok((StatusCode::CREATED, Json(poste_json(&etat, &p))))
}

async fn renouveler_poste_scan(
    State(etat): State<Etat>,
    auth: Auth,
    PathFr(id): PathFr<i64>,
) -> ApiResultat<Json<Value>> {
    auth.exiger(Role::Admin)?;
    let p = etat.base.renouveler_poste_scan(id).await?;
    etat.recharger_postes().await?;
    Ok(Json(poste_json(&etat, &p)))
}

async fn supprimer_poste_scan(
    State(etat): State<Etat>,
    auth: Auth,
    PathFr(id): PathFr<i64>,
) -> ApiResultat<StatusCode> {
    auth.exiger(Role::Admin)?;
    etat.base.supprimer_poste_scan(id).await?;
    etat.recharger_postes().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Dernière release publiée (pour le popup de mise à jour de l'application). Public
/// et mis en cache : l'application interroge GitHub via le serveur (sa CSP ne lui
/// permet pas d'appeler GitHub directement).
async fn derniere_release() -> Json<Value> {
    match crate::maj::derniere_release().await {
        Ok(r) => Json(json!({ "release": r })),
        Err(e) => Json(json!({ "release": null, "erreur": e })),
    }
}

// ------------------------------------------------------------ Mises à jour

/// Version installée, dernière version sur GitHub et état de la mise à jour.
async fn etat_mise_a_jour(State(etat): State<Etat>, auth: Auth) -> ApiResultat<Json<Value>> {
    auth.exiger(Role::Admin)?;
    let installe = crate::maj::commit_compile();
    let (derniere, erreur) = match crate::maj::derniere_version().await {
        Ok(d) => (Some(d), None),
        Err(e) => (None, Some(e)),
    };
    let a_jour = match (&derniere, installe.is_empty()) {
        (Some(d), false) => Some(d.commit == installe),
        _ => None, // version installée inconnue : impossible de comparer
    };
    Ok(Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "commit": installe,
        "depot": crate::maj::depot(),
        "derniere": derniere,
        "erreur": erreur,
        "a_jour": a_jour,
        "demande_en_attente": crate::maj::demande_en_attente(&etat.dossier_donnees),
        "dernier_resultat": crate::maj::dernier_resultat(&etat.dossier_donnees),
    })))
}

/// Demande au programme de mise à jour du PC de mettre Scantock à jour.
async fn demander_mise_a_jour(State(etat): State<Etat>, auth: Auth) -> ApiResultat<Json<Value>> {
    let u = auth.exiger(Role::Admin)?;
    crate::maj::demander(&etat.dossier_donnees, &u.nom)?;
    Ok(Json(json!({ "message": "Demande de mise à jour envoyée" })))
}
