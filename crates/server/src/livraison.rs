//! Bons de livraison : photo (ou PDF, Word…) lue par l'IA, articles rapprochés de
//! ceux du stock, puis entrée en stock en un clic.
//!
//! 1. `POST /livraison/lire` : l'IA lit le bon (fournisseur, numéro, lignes) ; chaque
//!    ligne est rapprochée d'un article existant (code, référence fournisseur, nom) ;
//! 2. `POST /livraison/appliquer` : crée les articles manquants et enregistre une
//!    entrée de stock par ligne, avec le numéro du bon en note.

use std::time::Duration;

use axum::body::Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use base64ct::{Base64, Encoding as _};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use scantock_core::documents::{self, TypeFichier};
use scantock_core::import_fichier::{self, normaliser};
use scantock_core::modeles::{
    Champ, DemandeMouvement, DonneesProduit, FiltreProduits, NouvelleCategorie, Produit, Role,
    TypeMouvement,
};
use scantock_core::Erreur;

use crate::api::QueryFr;
use crate::auth::{Auth, JsonFr};
use crate::erreur::{ApiErreur, ApiResultat};
use crate::etat::Etat;

/// Texte maximal confié à l'IA.
const MAX_TEXTE: usize = 40_000;

#[derive(Deserialize)]
pub struct NomFichier {
    #[serde(default)]
    nom: Option<String>,
}

/// Article du stock proposé pour une ligne du bon.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Correspondance {
    pub id: i64,
    pub nom: String,
    pub code: String,
    pub quantite: f64,
    pub unite: String,
    /// Comment l'article a été reconnu : `code`, `reference`, `nom` ou `ia`.
    pub par: &'static str,
}

/// Ligne lue sur le bon de livraison.
#[derive(Serialize, Debug, Default)]
pub struct LigneBon {
    pub reference: String,
    pub code_barres: String,
    pub nom: String,
    pub description: String,
    pub quantite: f64,
    pub unite: String,
    pub categorie: String,
    pub prix: Option<f64>,
    /// Ligne qui n'est pas un article stocké (frais de port, remise…).
    pub frais: bool,
    pub correspondance: Option<Correspondance>,
}

/// Lecture d'un bon de livraison (corps brut : photo, PDF, Word, texte…).
pub async fn lire(
    State(etat): State<Etat>,
    auth: Auth,
    QueryFr(q): QueryFr<NomFichier>,
    corps: Bytes,
) -> ApiResultat<Json<Value>> {
    let u = auth.exiger(Role::Utilisateur)?;
    if corps.is_empty() {
        return Err(ApiErreur::invalide("Fichier vide"));
    }
    let cfg = crate::ia::config(&etat.base).await.map_err(|_| {
        ApiErreur::new(
            StatusCode::BAD_REQUEST,
            "ia_absente",
            "Pour lire un bon de livraison, configurez l'assistant IA (Réglages → Assistant IA) \
             avec un modèle qui comprend les images (Google Gemini par exemple).",
        )
    })?;
    let nom = q.nom.unwrap_or_else(|| "bon".into());
    let octets = corps.to_vec();
    let message = if documents::type_fichier(&octets, &nom) == TypeFichier::Image {
        let mime = documents::type_image(&octets).unwrap_or("image/jpeg");
        json!({ "role": "user", "content": [
            { "type": "text", "text": "Voici la photo du bon de livraison." },
            { "type": "image_url", "image_url": {
                "url": format!("data:{mime};base64,{}", Base64::encode_string(&octets)) } }
        ]})
    } else {
        let n = nom.clone();
        let feuilles =
            tokio::task::spawn_blocking(move || import_fichier::lire_classeur(&octets, &n))
                .await
                .map_err(|_| ApiErreur::invalide("Fichier illisible"))??;
        let texte = feuilles
            .iter()
            .map(|f| documents::texte_de_lignes(&f.lignes, MAX_TEXTE))
            .collect::<Vec<_>>()
            .join("\n\n");
        json!({ "role": "user", "content": format!("Bon de livraison :\n{texte}") })
    };
    let refs = crate::fiche::referentiels(&etat.base).await;
    let consignes = format!(
        "Tu lis des bons de livraison (ou factures, bons de commande) pour les entrer dans un \
         logiciel de gestion de stock. Extrais CHAQUE ligne du document, dans l'ordre, sans en \
         oublier ni en inventer. Réponds UNIQUEMENT avec un objet JSON : {{\"fournisseur\": nom \
         de l'entreprise qui livre, \"numero\": numéro du bon, \"date\": date du document \
         (JJ/MM/AAAA) ou \"\", \"lignes\": [{{\"reference\": référence fournisseur de l'article \
         (souvent entre crochets, ex. F20-740) ou \"\", \"code_barres\": code EAN s'il figure \
         sinon \"\", \"nom\": désignation précise et lisible qui DISTINGUE les variantes (inclure \
         épaisseur, couleur, dimensions, finition… : deux références différentes ne doivent \
         jamais avoir le même nom ; ne pas répéter la référence dans le nom), \"description\": \
         autres détails de la ligne, \"quantite\": quantité LIVRÉE (nombre), \"unite\": unité \
         courte au singulier (une des unités possibles si elle convient, sinon par ex. \
         \"plaque\"), \"categorie\": une catégorie EXISTANTE si elle convient, sinon une catégorie \
         courte et générique, \"prix\": prix d'achat unitaire HT ou null, \"frais\": true si ce \
         n'est pas un article à stocker (frais de port ou de livraison, remise, emballage, \
         acompte), sinon false}}]}}.\n\n{}",
        refs.consigne()
    );
    let rep = crate::ia::discuter(
        &cfg,
        vec![json!({ "role": "system", "content": consignes }), message],
        0.1,
        Duration::from_secs(150),
    )
    .await
    .map_err(|e| ApiErreur::new(StatusCode::BAD_GATEWAY, "ia", &e))?;
    let v = crate::ia::extraire_json(&rep).ok_or_else(|| {
        ApiErreur::new(
            StatusCode::BAD_GATEWAY,
            "ia",
            "Bon de livraison illisible par l'IA",
        )
    })?;
    let mut lignes = lignes_bon(&v, &refs);
    if lignes.is_empty() {
        return Err(ApiErreur::invalide(
            "Aucun article trouvé sur ce document : reprenez la photo bien à plat et nette.",
        ));
    }
    let produits = etat
        .base
        .produits(&FiltreProduits {
            portee: u.portee(),
            ..Default::default()
        })
        .await?;
    for l in &mut lignes {
        if !l.frais {
            l.correspondance = rapprocher(l, &produits);
        }
    }
    // Lignes non reconnues : l'IA compare avec les articles les plus proches, en
    // appliquant les consignes maison (ex. : 1,5 mm = 1,6 mm). Sans réponse, tant pis.
    rapprocher_avec_ia(&cfg, &refs, &mut lignes, &produits).await;
    let texte = |c: &str| v[c].as_str().unwrap_or("").trim().to_string();
    Ok(Json(json!({
        "fournisseur": texte("fournisseur"),
        "numero": texte("numero"),
        "date": texte("date"),
        "lignes": lignes,
    })))
}

/// Convertit la réponse de l'IA en lignes propres.
fn lignes_bon(v: &Value, refs: &crate::fiche::Referentiels) -> Vec<LigneBon> {
    let texte = |a: &Value, c: &str| match &a[c] {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    let nombre = |a: &Value, c: &str| match &a[c] {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().replace(',', ".").parse::<f64>().ok(),
        _ => None,
    };
    let mut sortie = vec![];
    for a in v["lignes"].as_array().into_iter().flatten().take(500) {
        let nom = texte(a, "nom");
        let reference = texte(a, "reference")
            .trim_matches(|c| c == '[' || c == ']')
            .trim()
            .to_string();
        if nom.is_empty() && reference.is_empty() {
            continue;
        }
        let categorie = texte(a, "categorie");
        let categorie = if categorie.is_empty() {
            categorie
        } else {
            refs.categorie_existante(&categorie)
        };
        let code_barres: String = texte(a, "code_barres")
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        sortie.push(LigneBon {
            nom: if nom.is_empty() {
                reference.clone()
            } else {
                nom
            },
            reference,
            code_barres,
            description: texte(a, "description"),
            quantite: nombre(a, "quantite")
                .filter(|q| q.is_finite() && *q > 0.0)
                .unwrap_or(1.0),
            unite: texte(a, "unite").chars().take(20).collect(),
            categorie,
            prix: nombre(a, "prix").filter(|p| p.is_finite() && *p >= 0.0),
            frais: a["frais"].as_bool().unwrap_or(false),
            correspondance: None,
        });
    }
    sortie
}

/// Code comparable (majuscules, sans espaces).
fn code_net(c: &str) -> String {
    c.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_uppercase)
        .collect()
}

/// Cherche l'article du stock correspondant à une ligne du bon.
pub fn rapprocher(l: &LigneBon, produits: &[Produit]) -> Option<Correspondance> {
    let trouve = |p: &Produit, par: &'static str| Correspondance {
        id: p.id,
        nom: p.nom.clone(),
        code: p.code.clone(),
        quantite: p.quantite,
        unite: p.unite.clone(),
        par,
    };
    let codes: Vec<String> = [&l.code_barres, &l.reference]
        .into_iter()
        .map(|c| code_net(c))
        .filter(|c| !c.is_empty())
        .collect();
    // 1. Code-barres ou référence enregistrés comme code de l'article.
    if let Some(p) = produits
        .iter()
        .find(|p| p.codes.iter().any(|c| codes.contains(&code_net(c))))
    {
        return Some(trouve(p, "code"));
    }
    // 2. Référence fournisseur dans un champ personnalisé ou dans le nom.
    let reference = code_net(&l.reference);
    if reference.len() >= 3 {
        if let Some(p) = produits.iter().find(|p| {
            p.champs
                .iter()
                .any(|c| normaliser(&c.cle).starts_with("ref") && code_net(&c.valeur) == reference)
        }) {
            return Some(trouve(p, "reference"));
        }
        if let Some(p) = produits.iter().find(|p| {
            code_net(&p.nom)
                .split(|c: char| !c.is_alphanumeric() && c != '-' && c != '.' && c != '/')
                .any(|mot| mot == reference)
        }) {
            return Some(trouve(p, "reference"));
        }
    }
    // 3. Même nom (casse, accents, espaces ignorés).
    let nom = normaliser(&l.nom);
    if !nom.is_empty() {
        if let Some(p) = produits.iter().find(|p| normaliser(&p.nom) == nom) {
            return Some(trouve(p, "nom"));
        }
    }
    None
}

/// Mots d'une désignation (minuscules, sans accents, décimales avec un point).
fn mots(texte: &str) -> Vec<String> {
    normaliser(texte)
        .replace(',', ".")
        .split(|c: char| !c.is_alphanumeric() && c != '.')
        .map(|m| m.trim_matches('.').to_string())
        .filter(|m| !m.is_empty())
        .collect()
}

/// Articles du stock les plus proches d'une ligne (mots en commun), au plus `max`.
fn candidats<'a>(l: &LigneBon, produits: &'a [Produit], max: usize) -> Vec<&'a Produit> {
    let cible = mots(&format!("{} {}", l.nom, l.description));
    let mut notes: Vec<(usize, &Produit)> = produits
        .iter()
        .map(|p| {
            let m = mots(&format!("{} {}", p.nom, p.description));
            (
                cible
                    .iter()
                    .filter(|x| x.len() > 1 && m.contains(x))
                    .count(),
                p,
            )
        })
        .filter(|(n, _)| *n >= 2)
        .collect();
    notes.sort_by_key(|n| std::cmp::Reverse(n.0));
    notes.into_iter().take(max).map(|(_, p)| p).collect()
}

/// Demande à l'IA si une ligne non reconnue est en fait un article existant.
async fn rapprocher_avec_ia(
    cfg: &crate::ia::ConfigIa,
    refs: &crate::fiche::Referentiels,
    lignes: &mut [LigneBon],
    produits: &[Produit],
) {
    let mut questions = vec![];
    for (i, l) in lignes.iter().enumerate() {
        if l.frais || l.correspondance.is_some() {
            continue;
        }
        let c = candidats(l, produits, 8);
        if c.is_empty() {
            continue;
        }
        questions.push(json!({
            "ligne": i,
            "designation": format!("{} {}", l.nom, l.description).trim(),
            "reference": l.reference,
            "articles": c.iter().map(|p| json!({"id": p.id, "nom": p.nom, "description": p.description})).collect::<Vec<_>>(),
        }));
    }
    if questions.is_empty() {
        return;
    }
    let consignes = format!(
        "Tu compares des lignes d'un bon de livraison avec les articles déjà en stock. Pour \
         chaque ligne, choisis l'article qui est LE MÊME produit (même matière, couleur, \
         épaisseur, dimensions…, ou équivalent selon les consignes de l'entreprise), sinon null. \
         Dans le doute, null. Réponds UNIQUEMENT avec un objet JSON : {{\"choix\": \
         [{{\"ligne\": numéro, \"id\": id de l'article ou null}}]}}.{}",
        refs.consignes_maison()
    );
    let Ok(rep) = crate::ia::discuter(
        cfg,
        vec![
            json!({ "role": "system", "content": consignes }),
            json!({ "role": "user", "content": json!({ "lignes": questions }).to_string() }),
        ],
        0.0,
        Duration::from_secs(60),
    )
    .await
    else {
        return;
    };
    let Some(v) = crate::ia::extraire_json(&rep) else {
        return;
    };
    for c in v["choix"].as_array().into_iter().flatten() {
        let (Some(i), Some(id)) = (c["ligne"].as_u64(), c["id"].as_i64()) else {
            continue;
        };
        let Some(l) = lignes.get_mut(i as usize) else {
            continue;
        };
        // Seulement parmi les candidats proposés (pas d'identifiant inventé).
        if l.frais
            || l.correspondance.is_some()
            || !candidats(l, produits, 8).iter().any(|p| p.id == id)
        {
            continue;
        }
        if let Some(p) = produits.iter().find(|p| p.id == id) {
            l.correspondance = Some(Correspondance {
                id: p.id,
                nom: p.nom.clone(),
                code: p.code.clone(),
                quantite: p.quantite,
                unite: p.unite.clone(),
                par: "ia",
            });
        }
    }
}

/// Nouvel article à créer depuis une ligne du bon.
#[derive(Deserialize, Default)]
pub struct NouvelArticle {
    nom: String,
    #[serde(default)]
    reference: String,
    #[serde(default)]
    code_barres: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    unite: String,
    #[serde(default)]
    categorie: String,
    #[serde(default)]
    prix: Option<f64>,
}

#[derive(Deserialize)]
pub struct LigneAppliquee {
    /// Article existant ; sinon `nouveau` est créé.
    #[serde(default)]
    produit_id: Option<i64>,
    #[serde(default)]
    nouveau: Option<NouvelArticle>,
    quantite: f64,
}

#[derive(Deserialize)]
pub struct Application {
    #[serde(default)]
    fournisseur: String,
    #[serde(default)]
    numero: String,
    lignes: Vec<LigneAppliquee>,
}

/// Entre en stock les lignes validées du bon (et crée les articles manquants).
pub async fn appliquer(
    State(etat): State<Etat>,
    auth: Auth,
    JsonFr(a): JsonFr<Application>,
) -> ApiResultat<Json<Value>> {
    let u = auth.exiger(Role::Utilisateur)?;
    if a.lignes.is_empty() {
        return Err(ApiErreur::invalide("Aucune ligne à entrer en stock"));
    }
    let note = match (a.numero.trim(), a.fournisseur.trim()) {
        ("", "") => "Bon de livraison".to_string(),
        ("", f) => format!("Bon de livraison {f}"),
        (n, "") => format!("Bon de livraison {n}"),
        (n, f) => format!("Bon de livraison {n} ({f})"),
    };
    let note: String = note.chars().take(200).collect();
    let mut crees = 0;
    let mut entrees = 0;
    let mut erreurs: Vec<String> = vec![];
    let mut produits: Vec<i64> = vec![];
    for l in a.lignes.into_iter().take(500) {
        let libelle = l
            .nouveau
            .as_ref()
            .map(|n| n.nom.clone())
            .unwrap_or_else(|| format!("article n° {}", l.produit_id.unwrap_or_default()));
        let id = match (l.produit_id, l.nouveau) {
            (Some(id), _) => match crate::api::produit_autorise(&etat, u, id).await {
                Ok(_) => id,
                Err(e) => {
                    erreurs.push(format!("{libelle} : {}", e.message));
                    continue;
                }
            },
            (None, Some(n)) => match creer(&etat, u, &n, &a.fournisseur).await {
                Ok((id, nouveau)) => {
                    if nouveau {
                        crees += 1;
                    }
                    id
                }
                Err(e) => {
                    erreurs.push(format!("{libelle} : {}", e.message));
                    continue;
                }
            },
            (None, None) => continue,
        };
        if l.quantite > 0.0 {
            let d = DemandeMouvement {
                type_mouvement: TypeMouvement::Entree,
                quantite: l.quantite,
                emplacement_id: None,
                note: Some(note.clone()),
            };
            match crate::api::appliquer_mouvement(&etat, id, &d, u).await {
                Ok(_) => entrees += 1,
                Err(e) => {
                    erreurs.push(format!("{libelle} : {}", e.message));
                    continue;
                }
            }
        }
        produits.push(id);
    }
    Ok(Json(json!({
        "crees": crees,
        "entrees": entrees,
        "erreurs": erreurs,
        "produits": produits,
    })))
}

/// Crée l'article d'une ligne ; s'il existe déjà (même nom ou même code), le réutilise.
/// Renvoie son identifiant et vrai s'il vient d'être créé.
async fn creer(
    etat: &Etat,
    u: &scantock_core::modeles::Utilisateur,
    n: &NouvelArticle,
    fournisseur: &str,
) -> ApiResultat<(i64, bool)> {
    let reference = n.reference.trim();
    let code_barres = n.code_barres.trim();
    // Code principal : le code-barres s'il est connu, sinon la référence fournisseur
    // (scanner l'étiquette du fournisseur retrouve ainsi l'article).
    let (code, secondaires) = match (code_barres, reference) {
        ("", "") => (None, vec![]),
        ("", r) => (Some(r.to_string()), vec![]),
        (c, "") => (Some(c.to_string()), vec![]),
        (c, r) => (Some(c.to_string()), vec![r.to_string()]),
    };
    let mut champs = vec![];
    if !fournisseur.trim().is_empty() {
        champs.push(Champ {
            cle: "Fournisseur".into(),
            valeur: fournisseur.trim().chars().take(200).collect(),
        });
    }
    if !reference.is_empty() {
        champs.push(Champ {
            cle: "Référence fournisseur".into(),
            valeur: reference.into(),
        });
    }
    let categorie_id = categorie(etat, &n.categorie).await?;
    let mut d = DonneesProduit {
        code: code.clone(),
        codes_secondaires: Some(secondaires),
        nom: n.nom.clone(),
        description: Some(n.description.clone()),
        categorie_id,
        unite: Some(n.unite.clone()).filter(|s| !s.trim().is_empty()),
        quantite: Some(0.0),
        prix_achat: n.prix,
        champs: Some(champs),
        ..Default::default()
    };
    crate::api::encadrer_emplacement(u, &mut d)?;
    match etat.base.creer_produit(&d, Some(u)).await {
        Ok(p) => {
            crate::api::publier_creation(etat, &p).await;
            Ok((p.id, true))
        }
        Err(Erreur::NomExistant { id, .. }) => {
            // Même nom qu'un article existant : on lui ajoute le code de la ligne.
            if let Some(c) = &code {
                if let Ok(p) = etat.base.ajouter_code(id, c).await {
                    etat.diffuser(crate::etat::Evenement::Produit(p));
                }
            }
            Ok((id, false))
        }
        Err(e) => {
            // Code déjà utilisé : c'est cet article-là.
            if let Some(c) = &code {
                if let Some(p) = etat.base.produit_par_code(c).await? {
                    return Ok((p.id, false));
                }
            }
            Err(e.into())
        }
    }
}

/// Catégorie existante du même nom, sinon nouvelle catégorie.
async fn categorie(etat: &Etat, nom: &str) -> ApiResultat<Option<i64>> {
    let nom = nom.trim();
    if nom.is_empty() {
        return Ok(None);
    }
    let cible = normaliser(nom);
    if let Some(c) = etat
        .base
        .categories()
        .await?
        .into_iter()
        .find(|c| normaliser(&c.nom) == cible)
    {
        return Ok(Some(c.id));
    }
    let c = etat
        .base
        .creer_categorie(&NouvelleCategorie {
            nom: nom.chars().take(80).collect(),
            couleur: Some("#0f766e".into()),
        })
        .await?;
    Ok(Some(c.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn produit(id: i64, nom: &str, codes: &[&str], champs: &[(&str, &str)]) -> Produit {
        Produit {
            id,
            code: codes.first().unwrap_or(&"").to_string(),
            codes: codes.iter().map(|c| c.to_string()).collect(),
            nom: nom.into(),
            description: String::new(),
            categorie_id: None,
            categorie_nom: None,
            categorie_couleur: None,
            emplacement_id: None,
            emplacement_nom: None,
            unite: "plaque".into(),
            quantite: 2.0,
            seuil_min: 0.0,
            prix_achat: None,
            photo: None,
            champs: champs
                .iter()
                .map(|(c, v)| Champ {
                    cle: c.to_string(),
                    valeur: v.to_string(),
                })
                .collect(),
            stock_bas: false,
            cree_le: String::new(),
            modifie_le: String::new(),
        }
    }

    fn ligne(reference: &str, nom: &str) -> LigneBon {
        LigneBon {
            reference: reference.into(),
            nom: nom.into(),
            quantite: 1.0,
            ..Default::default()
        }
    }

    #[test]
    fn rapprochement_par_code_reference_et_nom() {
        let stock = vec![
            produit(1, "Formalu Evolution naturel mat 2 mm", &["f20-740"], &[]),
            produit(
                2,
                "Plaque alu 2,5",
                &["STK-000002"],
                &[("Référence fournisseur", "F25-740")],
            ),
            produit(3, "Plaque [F30-740] noire", &["STK-000003"], &[]),
            produit(4, "Gants nitrile", &["STK-000004"], &[]),
        ];
        let par = |l: LigneBon| rapprocher(&l, &stock).map(|c| (c.id, c.par));
        assert_eq!(par(ligne("F20-740", "Autre nom")), Some((1, "code")));
        assert_eq!(par(ligne("F25-740", "Formalu 2,5")), Some((2, "reference")));
        assert_eq!(
            par(ligne("F30-740", "Formalu noir")),
            Some((3, "reference"))
        );
        assert_eq!(par(ligne("", "GANTS  nitrile")), Some((4, "nom")));
        assert_eq!(par(ligne("X-1", "Inconnu")), None);
    }

    #[test]
    fn articles_proches_pour_l_ia() {
        let stock = vec![
            produit(1, "Formalu Evolution noir/blanc 1,6 mm", &["A"], &[]),
            produit(2, "Formalu Evolution or/noir 1,6 mm", &["B"], &[]),
            produit(3, "Gants nitrile", &["C"], &[]),
        ];
        let c = candidats(
            &ligne("", "Formalu Evolution noir / blanc 1.5 mm"),
            &stock,
            8,
        );
        assert_eq!(c.first().map(|p| p.id), Some(1));
        assert!(c.iter().all(|p| p.id != 3));
    }

    #[test]
    fn lecture_de_la_reponse_de_l_ia() {
        let refs = crate::fiche::Referentiels {
            categories: vec!["Plaques".into()],
            emplacements: vec![],
            unites: vec![],
            consignes: String::new(),
        };
        let v = json!({"lignes": [
            {"reference": "[F20-740]", "nom": "Formalu Evolution naturel mat 2 mm", "quantite": "1",
             "unite": "plaque", "categorie": "plaques", "frais": false},
            {"reference": "FL-001", "nom": "Frais de livraison", "quantite": 1, "frais": true},
            {"nom": "", "reference": ""}
        ]});
        let l = lignes_bon(&v, &refs);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].reference, "F20-740");
        assert_eq!(l[0].categorie, "Plaques");
        assert_eq!(l[0].quantite, 1.0);
        assert!(l[1].frais);
    }
}
