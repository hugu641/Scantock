//! Routes de l'assistant d'import : Excel, LibreOffice, CSV, Google Sheets, mais
//! aussi Word, PDF, texte et photos (bons de livraison, factures…).
//!
//! 1. `POST /import/fichier` ou `/import/lien` : lit le fichier, l'analyse et renvoie
//!    la proposition (feuille, ligne des titres, rôle de chaque colonne, aperçu).
//!    Un document mis en page (PDF, Word, photo) est confié à l'IA si elle est
//!    configurée : elle en extrait la liste des articles (feuille « Lu par l'IA ») ;
//! 2. `POST /import/analyser` : refait l'aperçu avec les choix de l'utilisateur ;
//!    `POST /import/ia` : fait lire la feuille par l'IA ;
//!    `POST /import/categories` : l'IA propose une catégorie aux articles qui n'en ont pas ;
//! 3. `POST /import/appliquer` : importe.

use std::collections::HashSet;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use base64ct::{Base64, Encoding as _};
use scantock_core::documents::{self, TypeFichier};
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
    lire_et_proposer(&etat, nom, corps.to_vec()).await
}

/// Nom de la feuille produite par l'IA.
const FEUILLE_IA: &str = "✨ Lu par l'IA";

/// Lit un fichier reçu (tous formats), le fait lire par l'IA si c'est un document,
/// le garde en mémoire et renvoie la proposition d'import.
async fn lire_et_proposer(etat: &Etat, nom: String, octets: Vec<u8>) -> ApiResultat<Json<Value>> {
    let genre = documents::type_fichier(&octets, &nom);
    let ia = crate::ia::config(&etat.base).await;
    let mut feuilles: Vec<Feuille> = vec![];
    let mut note_ia: Option<String> = None;
    if genre == TypeFichier::Image {
        // Photo d'un bon de livraison, d'une étiquette… : seule l'IA peut la lire.
        let cfg = ia.as_ref().map_err(|_| {
            ApiErreur::invalide(
                "Pour lire une photo, configurez l'assistant IA (Réglages → Assistant IA) avec un \
                 modèle qui comprend les images (Google Gemini par exemple).",
            )
        })?;
        let mime = documents::type_image(&octets).unwrap_or("image/jpeg");
        let f = lire_avec_ia(etat, cfg, Contenu::Image(&octets, mime))
            .await
            .map_err(|e| ApiErreur::new(StatusCode::BAD_GATEWAY, "ia", &e))?;
        feuilles.push(f);
    } else {
        let nom_lecture = nom.clone();
        // Lecture d'un gros classeur : hors du fil principal.
        let brutes = tokio::task::spawn_blocking(move || {
            import_fichier::lire_classeur(&octets, &nom_lecture)
        })
        .await
        .map_err(|_| ApiErreur::invalide("Fichier illisible"))??;
        if genre.est_document() || texte_libre(&brutes) {
            if let Ok(cfg) = &ia {
                let texte = documents::texte_de_lignes(&brutes[0].lignes, MAX_TEXTE_IA);
                match lire_avec_ia(etat, cfg, Contenu::Texte(&texte)).await {
                    Ok(f) => feuilles.push(f),
                    Err(e) => note_ia = Some(e),
                }
            }
        }
        feuilles.extend(brutes);
    }
    let lu_par_ia = feuilles.first().is_some_and(|f| f.nom == FEUILLE_IA);
    let index = if lu_par_ia {
        0
    } else {
        import_fichier::meilleure_feuille(&feuilles)
    };
    let jeton = etat.garder_import(nom.clone(), feuilles.clone());
    let mut r = reponse(etat, &jeton, &nom, &feuilles, index, None, None).await?;
    r.0["note_ia"] = json!(note_ia);
    r.0["document"] = json!(genre.est_document());
    Ok(r)
}

/// Feuille d'un fichier texte sans colonnes (une seule cellule par ligne) : mieux lue par l'IA.
fn texte_libre(feuilles: &[Feuille]) -> bool {
    feuilles.len() == 1 && {
        let l = &feuilles[0].lignes;
        let multi = l.iter().filter(|x| x.len() > 1).count();
        !l.is_empty() && multi * 3 < l.len()
    }
}

/// Texte maximal confié à l'IA (≈ 8 000 mots).
const MAX_TEXTE_IA: usize = 40_000;

enum Contenu<'a> {
    Texte(&'a str),
    Image(&'a [u8], &'a str),
}

/// Fait extraire à l'IA la liste des articles d'un document ; renvoie une feuille
/// aux colonnes bien nommées, que l'analyse habituelle reconnaît sans hésiter.
async fn lire_avec_ia(
    etat: &Etat,
    cfg: &crate::ia::ConfigIa,
    contenu: Contenu<'_>,
) -> Result<Feuille, String> {
    let refs = crate::fiche::referentiels(&etat.base).await;
    let consignes = format!(
        "Tu lis des documents d'entreprise (bons de livraison, factures, devis, inventaires, listes, \
         catalogues) pour les importer dans un logiciel de gestion de stock. Extrais CHAQUE article \
         (produit physique) du document, dans l'ordre, sans en oublier ni en inventer. Ignore les \
         totaux, frais de port, remises, TVA, adresses et mentions légales. Réponds UNIQUEMENT avec \
         un objet JSON : {{\"articles\": [{{\"code\": code-barres ou référence de l'article \
         (sinon \"\"), \"nom\": désignation complète, \"quantite\": nombre ou null, \"unite\": une \
         des unités possibles ou \"\", \"categorie\": une catégorie EXISTANTE si elle convient, \
         sinon une catégorie courte et générique que tu proposes, \"emplacement\": seulement s'il \
         figure dans le document, \"prix\": prix d'achat unitaire HT ou null}}]}}.\n\n{}",
        refs.consigne()
    );
    let message = match contenu {
        Contenu::Texte(t) => json!({ "role": "user", "content": format!("Document :\n{t}") }),
        Contenu::Image(octets, mime) => json!({ "role": "user", "content": [
            { "type": "text", "text": "Voici la photo du document à lire." },
            { "type": "image_url", "image_url": {
                "url": format!("data:{mime};base64,{}", Base64::encode_string(octets)) } }
        ]}),
    };
    let rep = crate::ia::discuter(
        cfg,
        vec![json!({ "role": "system", "content": consignes }), message],
        0.1,
        Duration::from_secs(150),
    )
    .await?;
    let v = crate::ia::extraire_json(&rep)
        .ok_or_else(|| "L'IA n'a pas renvoyé de liste d'articles lisible".to_string())?;
    let f = feuille_ia(&v, &refs);
    if f.lignes.len() <= 1 {
        return Err("L'IA n'a trouvé aucun article dans ce document".into());
    }
    Ok(f)
}

/// Convertit la réponse de l'IA en feuille (ligne de titres + une ligne par article).
fn feuille_ia(v: &Value, refs: &crate::fiche::Referentiels) -> Feuille {
    let texte = |a: &Value, c: &str| match &a[c] {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    let mut lignes = vec![[
        "Code",
        "Désignation",
        "Quantité",
        "Unité",
        "Catégorie",
        "Emplacement",
        "Prix d'achat",
    ]
    .map(String::from)
    .to_vec()];
    for a in v["articles"].as_array().into_iter().flatten().take(2000) {
        let nom = texte(a, "nom");
        if nom.is_empty() {
            continue;
        }
        let categorie = texte(a, "categorie");
        let categorie = if categorie.is_empty() {
            categorie
        } else {
            refs.categorie_existante(&categorie)
        };
        lignes.push(vec![
            texte(a, "code"),
            nom,
            texte(a, "quantite"),
            texte(a, "unite"),
            categorie,
            texte(a, "emplacement"),
            texte(a, "prix"),
        ]);
    }
    Feuille {
        nom: FEUILLE_IA.into(),
        lignes,
    }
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
    lire_et_proposer(&etat, nom, octets.to_vec()).await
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

/// Fait lire la feuille choisie par l'IA (tableau désordonné, document…).
pub async fn lire_ia(
    State(etat): State<Etat>,
    auth: Auth,
    JsonFr(r): JsonFr<Reglages>,
) -> ApiResultat<Json<Value>> {
    auth.exiger(RoleUtilisateur::Utilisateur)?;
    let f = etat.fichier_import(&r.jeton).ok_or_else(fichier_expire)?;
    let cfg = crate::ia::config(&etat.base)
        .await
        .map_err(|e| ApiErreur::invalide(&e))?;
    let source = f
        .feuilles
        .get(r.feuille)
        .ok_or_else(|| ApiErreur::invalide("Feuille inconnue"))?;
    let texte = documents::texte_de_lignes(&source.lignes, MAX_TEXTE_IA);
    let lue = lire_avec_ia(&etat, &cfg, Contenu::Texte(&texte))
        .await
        .map_err(|e| ApiErreur::new(StatusCode::BAD_GATEWAY, "ia", &e))?;
    let mut feuilles: Vec<Feuille> = f
        .feuilles
        .iter()
        .filter(|x| x.nom != FEUILLE_IA)
        .cloned()
        .collect();
    feuilles.insert(0, lue);
    etat.maj_import(&r.jeton, feuilles.clone());
    reponse(&etat, &r.jeton, &f.nom, &feuilles, 0, None, None).await
}

/// L'IA propose une catégorie à chaque article qui n'en a pas.
pub async fn categories_ia(
    State(etat): State<Etat>,
    auth: Auth,
    JsonFr(r): JsonFr<Reglages>,
) -> ApiResultat<Json<Value>> {
    auth.exiger(RoleUtilisateur::Utilisateur)?;
    let f = etat.fichier_import(&r.jeton).ok_or_else(fichier_expire)?;
    let cfg = crate::ia::config(&etat.base)
        .await
        .map_err(|e| ApiErreur::invalide(&e))?;
    let mut feuille = f
        .feuilles
        .get(r.feuille)
        .cloned()
        .ok_or_else(|| ApiErreur::invalide("Feuille inconnue"))?;
    let analyse = import_fichier::analyser(&feuille, titres(&r));
    let mut roles = r
        .roles
        .clone()
        .unwrap_or_else(|| analyse.colonnes.iter().map(|c| c.role).collect());
    let col_nom = roles
        .iter()
        .position(|x| *x == Role::Nom)
        .ok_or_else(|| ApiErreur::invalide("Indiquez d'abord la colonne du nom des articles"))?;
    let titres_l = analyse.ligne_titres;
    // Colonne des catégories : celle du fichier, sinon une nouvelle à la fin.
    let col_cat = match roles.iter().position(|x| *x == Role::Categorie) {
        Some(c) => c,
        None => {
            let c = feuille
                .lignes
                .iter()
                .map(Vec::len)
                .max()
                .unwrap_or(0)
                .max(roles.len());
            roles.resize(c, Role::Ignorer);
            roles.push(Role::Categorie);
            c
        }
    };
    let debut = titres_l.map_or(0, |t| t + 1);
    fn cellule(l: &[String], i: usize) -> &str {
        l.get(i).map(|s| s.trim()).unwrap_or("")
    }
    let mut a_classer: Vec<String> = feuille.lignes[debut.min(feuille.lignes.len())..]
        .iter()
        .filter(|l| cellule(l, col_cat).is_empty())
        .map(|l| cellule(l, col_nom).to_string())
        .filter(|n| !n.is_empty())
        .collect();
    a_classer.sort();
    a_classer.dedup();
    a_classer.truncate(400);
    if a_classer.is_empty() {
        return Err(ApiErreur::invalide(
            "Tous les articles ont déjà une catégorie",
        ));
    }
    let refs = crate::fiche::referentiels(&etat.base).await;
    let consignes = format!(
        "Tu ranges les articles d'un stock d'entreprise par catégorie. Pour chaque article, choisis \
         une catégorie EXISTANTE si elle convient ; sinon propose une catégorie courte et générique \
         (2 ou 3 mots, au pluriel si naturel, ex. « Câbles », « Visserie », « Éclairage »), en \
         réutilisant les mêmes nouvelles catégories pour les articles semblables : une dizaine de \
         catégories au total suffit en général. Réponds UNIQUEMENT avec un objet JSON \
         {{\"categories\": {{\"nom de l'article exactement comme fourni\": \"catégorie\"}}}}.\n\n{}",
        refs.consigne()
    );
    let rep = crate::ia::discuter(
        &cfg,
        vec![
            json!({ "role": "system", "content": consignes }),
            json!({ "role": "user", "content": format!("Articles :\n{}", a_classer.join("\n")) }),
        ],
        0.1,
        Duration::from_secs(120),
    )
    .await
    .map_err(|e| ApiErreur::new(StatusCode::BAD_GATEWAY, "ia", &e))?;
    let v = crate::ia::extraire_json(&rep).ok_or_else(|| {
        ApiErreur::new(StatusCode::BAD_GATEWAY, "ia", "Réponse de l'IA illisible")
    })?;
    let carte = v["categories"].as_object().cloned().unwrap_or_default();
    let mut classes = 0usize;
    for (i, l) in feuille.lignes.iter_mut().enumerate() {
        if Some(i) == titres_l {
            if l.len() <= col_cat {
                l.resize(col_cat + 1, String::new());
            }
            if l[col_cat].trim().is_empty() {
                l[col_cat] = "Catégorie".into();
            }
            continue;
        }
        if i < debut || !cellule(l, col_cat).is_empty() {
            continue;
        }
        let nom = cellule(l, col_nom).to_string();
        if let Some(c) = carte.get(&nom).and_then(|c| c.as_str()).map(str::trim) {
            if !c.is_empty() {
                if l.len() <= col_cat {
                    l.resize(col_cat + 1, String::new());
                }
                l[col_cat] = refs.categorie_existante(c);
                classes += 1;
            }
        }
    }
    let mut feuilles: Vec<Feuille> = f.feuilles.as_ref().clone();
    feuilles[r.feuille] = feuille;
    etat.maj_import(&r.jeton, feuilles.clone());
    let lt = r.ligne_titres.map(|n| usize::try_from(n).ok());
    let mut rep = reponse(
        &etat,
        &r.jeton,
        &f.nom,
        &feuilles,
        r.feuille,
        lt,
        Some(roles),
    )
    .await?;
    rep.0["classes"] = json!(classes);
    Ok(rep)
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
