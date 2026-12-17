//! Recherche d'un article inconnu à partir de son code-barres, dans des bases ouvertes.
//!
//! Seul le code-barres (chiffres uniquement) quitte le serveur. Le résultat n'est qu'une
//! suggestion : l'utilisateur la vérifie et la valide dans le formulaire habituel.

use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Suggestion {
    pub nom: String,
    pub description: String,
    pub marque: String,
    pub source: String,
    /// Adresse d'une photo du produit, si la base en a une.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
}

/// Un code-barres du commerce : 6 à 14 chiffres (EAN-8, UPC-A, EAN-13, GTIN-14).
pub fn code_valide(code: &str) -> bool {
    (6..=14).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_digit())
}

fn texte(v: &Value, cle: &str) -> String {
    v[cle].as_str().unwrap_or("").trim().to_string()
}

/// Extrait une suggestion d'une réponse de la famille « Open * Facts ».
pub fn lire_open_facts(v: &Value, source: &str) -> Option<Suggestion> {
    if v["status"].as_i64() != Some(1) {
        return None;
    }
    let p = &v["product"];
    let nom = texte(p, "product_name_fr");
    let nom = if nom.is_empty() {
        texte(p, "product_name")
    } else {
        nom
    };
    if nom.is_empty() {
        return None;
    }
    let marque = texte(p, "brands")
        .split(',')
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    let mut morceaux = vec![];
    for cle in ["generic_name_fr", "generic_name", "quantity"] {
        let t = texte(p, cle);
        if !t.is_empty() && !morceaux.contains(&t) {
            morceaux.push(t);
        }
    }
    let image = ["image_front_url", "image_url"]
        .iter()
        .map(|c| texte(p, c))
        .find(|u| u.starts_with("https://"));
    Some(Suggestion {
        nom,
        description: morceaux.join(" · "),
        marque,
        source: source.into(),
        image,
    })
}

/// Extrait une suggestion d'une réponse UPCitemdb.
pub fn lire_upcitemdb(v: &Value) -> Option<Suggestion> {
    let i = v["items"].get(0)?;
    let nom = texte(i, "title");
    if nom.is_empty() {
        return None;
    }
    Some(Suggestion {
        nom,
        description: texte(i, "description"),
        marque: texte(i, "brand"),
        source: "UPCitemdb".into(),
        image: i["images"].as_array().and_then(|l| {
            l.iter()
                .filter_map(|u| u.as_str())
                .find(|u| u.starts_with("https://"))
                .map(String::from)
        }),
    })
}

async fn json(client: &reqwest::Client, url: &str) -> Option<Value> {
    let rep = client.get(url).send().await.ok()?;
    if !rep.status().is_success() {
        return None;
    }
    rep.json().await.ok()
}

pub async fn chercher(code: &str) -> Option<Suggestion> {
    if !code_valide(code) {
        return None;
    }
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(4))
        .user_agent("Scantock (logiciel libre de gestion de stock)")
        .build()
        .ok()?;
    // Les trois bases « Open * Facts » sont interrogées en parallèle.
    let champs = "status,product";
    let url = |hote: &str| {
        format!("https://{hote}/api/v2/product/{code}.json?fields={champs},product_name,product_name_fr,brands,generic_name,generic_name_fr,quantity,image_front_url,image_url")
    };
    let (ua, ub, uc) = (
        url("world.openproductsfacts.org"),
        url("world.openfoodfacts.org"),
        url("world.openbeautyfacts.org"),
    );
    let (a, b, c) = tokio::join!(json(&client, &ua), json(&client, &ub), json(&client, &uc));
    if let Some(s) = a.and_then(|v| lire_open_facts(&v, "Open Products Facts")) {
        return Some(s);
    }
    if let Some(s) = b.and_then(|v| lire_open_facts(&v, "Open Food Facts")) {
        return Some(s);
    }
    if let Some(s) = c.and_then(|v| lire_open_facts(&v, "Open Beauty Facts")) {
        return Some(s);
    }
    json(
        &client,
        &format!("https://api.upcitemdb.com/prod/trial/lookup?upc={code}"),
    )
    .await
    .and_then(|v| lire_upcitemdb(&v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn seuls_les_vrais_codes_barres_sortent() {
        assert!(code_valide("3017620422003"));
        assert!(!code_valide("SCT-000123"));
        assert!(!code_valide("123"));
    }

    #[test]
    fn lecture_open_facts() {
        let v = json!({"status":1,"product":{"product_name":"Pâte à tartiner","brands":"Nutella,Ferrero","quantity":"400 g"}});
        let s = lire_open_facts(&v, "Open Food Facts").unwrap();
        assert_eq!(s.nom, "Pâte à tartiner");
        assert_eq!(s.marque, "Nutella");
        assert_eq!(s.description, "400 g");
        assert!(lire_open_facts(&json!({"status":0}), "x").is_none());
    }

    #[test]
    fn lecture_upcitemdb() {
        let v =
            json!({"items":[{"title":"Disjoncteur 16A","brand":"Legrand","description":"1P+N"}]});
        assert_eq!(lire_upcitemdb(&v).unwrap().marque, "Legrand");
        assert!(lire_upcitemdb(&json!({"items":[]})).is_none());
    }
}
