//! Fiche d'article automatique : à partir d'une référence (code-barres, référence
//! fabricant, nom), rassemble ce que l'on trouve dans les bases ouvertes et sur
//! Internet, demande à l'IA de proposer une fiche propre (nom, description,
//! catégorie parmi les existantes, unité…) et cherche des photos du produit.
//!
//! Tout n'est qu'une proposition : l'utilisateur valide dans le formulaire.

use std::time::Duration;

use axum::extract::State;
use axum::Json;
use base64ct::{Base64, Encoding as _};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use scantock_core::modeles::Role;
use scantock_core::Base;

use crate::auth::{Auth, JsonFr};
use crate::erreur::{ApiErreur, ApiResultat};
use crate::etat::Etat;
use crate::recherche::{self, Suggestion};
use crate::web::{self, ResultatWeb};

/// Nombre maximal de photos proposées.
const MAX_IMAGES: usize = 4;

/// Catégories, emplacements et unités existants (pour que l'IA les réutilise).
pub struct Referentiels {
    pub categories: Vec<String>,
    pub emplacements: Vec<String>,
    pub unites: Vec<String>,
    /// Consignes maison de l'entreprise (Réglages → Assistant IA).
    pub consignes: String,
}

pub async fn referentiels(base: &Base) -> Referentiels {
    let categories = base
        .categories()
        .await
        .map(|l| l.into_iter().map(|c| c.nom).collect())
        .unwrap_or_default();
    let emplacements = base
        .emplacements()
        .await
        .map(|l| l.into_iter().map(|e| e.nom).collect())
        .unwrap_or_default();
    let reglages = base.reglages().await.ok();
    let consignes = reglages
        .as_ref()
        .and_then(|r| r.get("ia_consignes"))
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let unites = reglages
        .and_then(|r| r.get("unites").cloned())
        .and_then(|u| serde_json::from_str::<Vec<String>>(&u).ok())
        .unwrap_or_else(|| {
            ["pièce", "boîte", "carton", "kg", "litre", "mètre"]
                .map(String::from)
                .to_vec()
        });
    Referentiels {
        categories,
        emplacements,
        unites,
        consignes,
    }
}

impl Referentiels {
    /// Texte décrivant les listes existantes, pour les consignes de l'IA.
    pub fn consigne(&self) -> String {
        let liste = |l: &[String]| {
            if l.is_empty() {
                "(aucune pour l'instant)".to_string()
            } else {
                l.iter().take(200).cloned().collect::<Vec<_>>().join(" ; ")
            }
        };
        let mut texte = format!(
            "Catégories existantes : {}\nEmplacements existants : {}\nUnités possibles : {}",
            liste(&self.categories),
            liste(&self.emplacements),
            liste(&self.unites)
        );
        texte.push_str(&self.consignes_maison());
        texte
    }

    /// Consignes maison, à respecter en priorité (vide s'il n'y en a pas).
    pub fn consignes_maison(&self) -> String {
        if self.consignes.is_empty() {
            String::new()
        } else {
            format!(
                "\n\nCONSIGNES DE L'ENTREPRISE (à respecter en priorité, pour les noms, les \
                 descriptions et pour reconnaître les articles identiques) :\n{}",
                self.consignes
            )
        }
    }

    /// Nom de catégorie existante équivalent (casse et accents ignorés), sinon le nom proposé.
    pub fn categorie_existante(&self, nom: &str) -> String {
        let n = scantock_core::import_fichier::normaliser(nom);
        self.categories
            .iter()
            .find(|c| scantock_core::import_fichier::normaliser(c) == n)
            .cloned()
            .unwrap_or_else(|| nom.trim().to_string())
    }
}

#[derive(Deserialize)]
pub struct Demande {
    #[serde(default)]
    reference: String,
    #[serde(default)]
    nom: String,
    /// Faux : ne cherche pas de photos (fiche existante qui en a déjà une).
    #[serde(default = "vrai")]
    images: bool,
}

fn vrai() -> bool {
    true
}

#[derive(Serialize)]
struct Image {
    /// Photo encodée (`data:image/…;base64,…`), prête à afficher et à enregistrer.
    donnees: String,
    source: String,
}

fn texte(v: &Value, cle: &str) -> String {
    v[cle].as_str().unwrap_or("").trim().to_string()
}

/// Consignes données à l'IA pour rédiger la fiche.
fn invite(
    reference: &str,
    nom: &str,
    base_ouverte: Option<&Suggestion>,
    web: &[ResultatWeb],
    r: &Referentiels,
) -> String {
    let mut s = String::new();
    if !reference.is_empty() {
        s += &format!("Référence ou code saisi : {reference}\n");
    }
    if !nom.is_empty() {
        s += &format!("Nom saisi : {nom}\n");
    }
    if let Some(b) = base_ouverte {
        s += &format!(
            "Base {} : {} — marque {} — {}\n",
            b.source, b.nom, b.marque, b.description
        );
    }
    if !web.is_empty() {
        s += "Résultats de recherche Internet :\n";
        if web
            .iter()
            .any(|w| w.titre.starts_with("Source fournisseur"))
        {
            s += "Les « Source fournisseur » sont des sites choisis par l'entreprise : fais-leur confiance en priorité.\n";
        }
        for w in web.iter().take(8) {
            s += &format!("- {} : {} ({})\n", w.titre, w.extrait, w.url);
        }
    }
    s += &format!("\n{}\n", r.consigne());
    s
}

/// Proposition de fiche pour une référence (utilisateur connecté).
pub async fn fiche(
    State(etat): State<Etat>,
    auth: Auth,
    JsonFr(d): JsonFr<Demande>,
) -> ApiResultat<Json<Value>> {
    auth.exiger(Role::Utilisateur)?;
    proposer(&etat, d).await.map(Json)
}

/// Proposition de fiche depuis le téléphone (poste de scan ou téléphone relié au PC).
pub async fn fiche_distante(
    State(etat): State<Etat>,
    axum::extract::Path(jeton): axum::extract::Path<String>,
    JsonFr(d): JsonFr<Demande>,
) -> ApiResultat<Json<Value>> {
    let a = etat
        .appairage(&jeton)
        .ok_or_else(crate::api::appairage_expire)?;
    if !a.peut_creer {
        return Err(scantock_core::erreur::Erreur::Interdit.into());
    }
    proposer(&etat, d).await.map(Json)
}

/// Code interne de Scantock (`STK-000123`…) : inutile de le chercher sur Internet.
pub fn code_interne(code: &str, prefixe: &str) -> bool {
    let prefixe = if prefixe.trim().is_empty() {
        "STK"
    } else {
        prefixe.trim()
    };
    code.strip_prefix(prefixe)
        .map(|r| r.trim_start_matches('-'))
        .is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()))
}

/// Rassemble bases ouvertes, Internet et IA pour proposer une fiche.
async fn proposer(etat: &Etat, d: Demande) -> ApiResultat<Value> {
    let reference = d.reference.trim().chars().take(200).collect::<String>();
    let nom_saisi = d.nom.trim().chars().take(200).collect::<String>();
    if reference.is_empty() && nom_saisi.is_empty() {
        return Err(ApiErreur::invalide(
            "Saisissez une référence, un code-barres ou un nom",
        ));
    }
    let reglages = etat.base.reglages().await?;
    let prefixe = reglages
        .get("prefixe_code_interne")
        .cloned()
        .unwrap_or_default();
    if nom_saisi.is_empty() && (code_interne(&reference, &prefixe) || reference.contains("://")) {
        return Ok(
            json!({ "nom": "", "description": "", "categorie": null, "categorie_existe": false,
            "unite": null, "champs": [], "images": [], "sources": [], "liens": [],
            "ia": false, "web": false, "erreur_ia": null }),
        );
    }
    let sources = reglages.get("web_sources").cloned().unwrap_or_default();
    let bases_ouvertes = reglages.get("recherche_code").is_none_or(|v| v != "0");
    let web_cfg = web::config(&etat.base).await;
    let ia_cfg = crate::ia::config(&etat.base).await.ok();

    // 1. Bases ouvertes (code-barres) et recherche web, en parallèle.
    let code = reference.replace([' ', '-'], "");
    let requete = if nom_saisi.is_empty() {
        reference.clone()
    } else if reference.is_empty() {
        nom_saisi.clone()
    } else {
        format!("{reference} {nom_saisi}")
    };
    let (base_ouverte, resultats) = tokio::join!(
        async {
            if bases_ouvertes && recherche::code_valide(&code) {
                recherche::chercher(&code).await
            } else {
                None
            }
        },
        async {
            match &web_cfg {
                Some(c) => {
                    // Sites fournisseurs choisis par l'entreprise : fouillés en premier.
                    let (mut maison, general) = tokio::join!(
                        web::sources::chercher(&sources, &reference, &requete),
                        web::chercher(c, &requete)
                    );
                    for g in general {
                        if !maison.iter().any(|m| m.url == g.url) {
                            maison.push(g);
                        }
                    }
                    maison
                }
                None => vec![],
            }
        }
    );
    let refs = referentiels(&etat.base).await;

    // 2. Fiche rédigée par l'IA (ou, à défaut, d'après la base ouverte).
    let mut fiche = json!({});
    let mut erreur_ia = None;
    if let Some(cfg) = &ia_cfg {
        let consignes = "Tu aides à créer la fiche d'un article dans un logiciel de gestion de stock \
            d'entreprise (électricité, plomberie, outillage, fournitures, alimentaire…). \
            À partir des informations fournies (et de tes connaissances, ou d'Internet si tu y as accès), \
            identifie précisément le produit. Réponds UNIQUEMENT avec un objet JSON : \
            {\"nom\": nom commercial court et précis en français (marque + type + caractéristique clé), \
             \"description\": une phrase utile (caractéristiques techniques, conditionnement), \
             \"marque\": \"\", \"reference_fabricant\": \"\", \
             \"categorie\": une catégorie EXISTANTE si l'une convient, sinon un nom de catégorie court et générique, \
             \"unite\": une des unités possibles, \
             \"champs\": [{\"cle\": \"Fournisseur\" ou \"Tension\" ou autre caractéristique utile, \"valeur\": \"\"}], \
             \"confiance\": nombre de 0 à 100}. \
            Si tu ne reconnais pas le produit, laisse \"nom\" vide et mets une confiance faible. N'invente rien.";
        let message = invite(
            &reference,
            &nom_saisi,
            base_ouverte.as_ref(),
            &resultats,
            &refs,
        );
        match crate::ia::discuter(
            cfg,
            vec![
                json!({ "role": "system", "content": consignes }),
                json!({ "role": "user", "content": message }),
            ],
            0.2,
            Duration::from_secs(45),
        )
        .await
        {
            Ok(rep) => match crate::ia::extraire_json(&rep) {
                Some(v) => fiche = v,
                None => erreur_ia = Some("Réponse de l'IA illisible".to_string()),
            },
            Err(e) => erreur_ia = Some(e),
        }
    }
    let mut nom = texte(&fiche, "nom");
    let mut description = texte(&fiche, "description");
    let mut marque = texte(&fiche, "marque");
    if nom.is_empty() {
        if let Some(b) = &base_ouverte {
            nom = if b.marque.is_empty() || b.nom.to_lowercase().contains(&b.marque.to_lowercase())
            {
                b.nom.clone()
            } else {
                format!("{} — {}", b.nom, b.marque)
            };
            if description.is_empty() {
                description = b.description.clone();
            }
            if marque.is_empty() {
                marque = b.marque.clone();
            }
        }
    }
    let categorie = Some(texte(&fiche, "categorie"))
        .filter(|c| !c.is_empty())
        .map(|c| refs.categorie_existante(&c));
    let unite = Some(texte(&fiche, "unite")).filter(|u| refs.unites.contains(u));
    let mut champs: Vec<Value> = fiche["champs"]
        .as_array()
        .map(|l| {
            l.iter()
                .filter(|c| !texte(c, "cle").is_empty() && !texte(c, "valeur").is_empty())
                .take(8)
                .map(|c| json!({ "cle": texte(c, "cle"), "valeur": texte(c, "valeur") }))
                .collect()
        })
        .unwrap_or_default();
    let reference_fabricant = texte(&fiche, "reference_fabricant");
    if !reference_fabricant.is_empty() && reference_fabricant != reference {
        champs.insert(
            0,
            json!({ "cle": "Référence fabricant", "valeur": reference_fabricant }),
        );
    }
    if !marque.is_empty() && !champs.iter().any(|c| texte(c, "cle") == "Marque") {
        champs.insert(0, json!({ "cle": "Marque", "valeur": marque }));
    }

    // 3. Photos : base ouverte, puis recherche d'images sur Internet.
    let mut images: Vec<Image> = vec![];
    if d.images {
        let mut adresses: Vec<(String, String)> = vec![];
        if let Some(u) = base_ouverte.as_ref().and_then(|b| b.image.clone()) {
            let source = base_ouverte
                .as_ref()
                .map(|b| b.source.clone())
                .unwrap_or_default();
            adresses.push((u, source));
        }
        if let Some(c) = &web_cfg {
            let q = if nom.is_empty() {
                requete.clone()
            } else if reference.is_empty() || nom.contains(&reference) {
                nom.clone()
            } else {
                format!("{nom} {reference}")
            };
            for u in web::images(c, &q).await.into_iter().take(8) {
                let source = reqwest::Url::parse(&u)
                    .ok()
                    .and_then(|x| {
                        x.host_str()
                            .map(|h| h.trim_start_matches("www.").to_string())
                    })
                    .unwrap_or_default();
                adresses.push((u, source));
            }
        }
        let telechargements = adresses.iter().map(|(u, _)| web::telecharger_image(u));
        let resultats_img = futures_util::future::join_all(telechargements).await;
        for ((_, source), r) in adresses.into_iter().zip(resultats_img) {
            if let Some((octets, mime)) = r {
                images.push(Image {
                    donnees: format!("data:{mime};base64,{}", Base64::encode_string(&octets)),
                    source,
                });
                if images.len() >= MAX_IMAGES {
                    break;
                }
            }
        }
    }

    let mut sources: Vec<String> = vec![];
    if let Some(b) = &base_ouverte {
        sources.push(b.source.clone());
    }
    if !resultats.is_empty() {
        sources.push("Internet".into());
    }
    if ia_cfg.is_some() && erreur_ia.is_none() {
        sources.push("IA".into());
    }
    Ok(json!({
        "nom": nom,
        "description": description,
        "categorie": categorie,
        "categorie_existe": categorie.as_ref().is_some_and(|c| refs.categories.contains(c)),
        "unite": unite,
        "champs": champs,
        "images": images,
        "sources": sources,
        "liens": resultats.iter().take(3).collect::<Vec<_>>(),
        "ia": ia_cfg.is_some(),
        "web": web_cfg.is_some(),
        "erreur_ia": erreur_ia,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_categories_existantes_sont_reutilisees() {
        let r = Referentiels {
            categories: vec!["Électricité".into(), "Visserie".into()],
            emplacements: vec![],
            unites: vec!["pièce".into()],
            consignes: String::new(),
        };
        assert_eq!(r.categorie_existante("electricite"), "Électricité");
        assert_eq!(r.categorie_existante(" Plomberie "), "Plomberie");
        assert!(r.consigne().contains("Visserie"));
    }

    #[test]
    fn les_codes_internes_ne_sont_pas_cherches() {
        assert!(code_interne("STK-000123", ""));
        assert!(code_interne("ATL-42", "ATL"));
        assert!(!code_interne("3017620422003", ""));
        assert!(!code_interne("LEG-406773", ""));
    }
}
