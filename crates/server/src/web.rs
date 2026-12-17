//! Recherche sur Internet (facultative) : donne à l'IA des informations fraîches sur
//! une référence et trouve des photos de produits.
//!
//! Deux services au choix, avec la clé de l'administrateur :
//! - **Serper** (résultats Google) : <https://serper.dev>, 2 500 recherches offertes ;
//! - **Brave Search** : <https://api.search.brave.com>.
//!
//! Seule la référence ou le nom de l'article est envoyé.

use std::net::IpAddr;
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};

use scantock_core::documents::type_image;
use scantock_core::Base;

/// Taille maximale d'une photo téléchargée.
const TAILLE_MAX_IMAGE: usize = 3 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fournisseur {
    Serper,
    Brave,
}

pub struct ConfigWeb {
    pub fournisseur: Fournisseur,
    pub cle: String,
}

/// Configuration de la recherche Internet, si l'administrateur l'a activée.
pub async fn config(base: &Base) -> Option<ConfigWeb> {
    let r = base.reglages().await.ok()?;
    let cle = r.get("web_cle").map(|s| s.trim().to_string())?;
    if cle.is_empty() {
        return None;
    }
    let fournisseur = match r.get("web_fournisseur").map(String::as_str) {
        Some("brave") => Fournisseur::Brave,
        Some("serper") => Fournisseur::Serper,
        _ => return None,
    };
    Some(ConfigWeb { fournisseur, cle })
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ResultatWeb {
    pub titre: String,
    pub url: String,
    pub extrait: String,
}

fn client(delai: u64) -> Option<reqwest::Client> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .timeout(Duration::from_secs(delai))
        .user_agent("Mozilla/5.0 (compatible; Scantock; logiciel libre de gestion de stock)")
        .redirect(reqwest::redirect::Policy::custom(|tentative| {
            if tentative.previous().len() >= 4 || !adresse_publique(tentative.url()) {
                tentative.stop()
            } else {
                tentative.follow()
            }
        }))
        .build()
        .ok()
}

fn texte(v: &Value, cle: &str) -> String {
    v[cle].as_str().unwrap_or("").trim().to_string()
}

/// Résultats web d'une réponse Serper.
pub fn lire_serper(v: &Value) -> Vec<ResultatWeb> {
    v["organic"]
        .as_array()
        .map(|l| {
            l.iter()
                .map(|r| ResultatWeb {
                    titre: texte(r, "title"),
                    url: texte(r, "link"),
                    extrait: texte(r, "snippet"),
                })
                .filter(|r| !r.titre.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// Résultats web d'une réponse Brave.
pub fn lire_brave(v: &Value) -> Vec<ResultatWeb> {
    v["web"]["results"]
        .as_array()
        .map(|l| {
            l.iter()
                .map(|r| ResultatWeb {
                    titre: texte(r, "title"),
                    url: texte(r, "url"),
                    extrait: texte(r, "description")
                        .replace("<strong>", "")
                        .replace("</strong>", ""),
                })
                .filter(|r| !r.titre.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// Adresses d'images d'une réponse Serper ou Brave.
pub fn lire_images(v: &Value) -> Vec<String> {
    let serper = v["images"].as_array().map(|l| {
        l.iter()
            .map(|i| texte(i, "imageUrl"))
            .filter(|u| !u.is_empty())
            .collect::<Vec<_>>()
    });
    let brave = v["results"].as_array().map(|l| {
        l.iter()
            .map(|i| {
                let u = texte(&i["properties"], "url");
                if u.is_empty() {
                    texte(&i["thumbnail"], "src")
                } else {
                    u
                }
            })
            .filter(|u| !u.is_empty())
            .collect::<Vec<_>>()
    });
    serper.or(brave).unwrap_or_default()
}

async fn requete(cfg: &ConfigWeb, genre: &str, q: &str) -> Option<Value> {
    let client = client(8)?;
    let rep = match cfg.fournisseur {
        Fournisseur::Serper => client
            .post(format!("https://google.serper.dev/{genre}"))
            .header("X-API-KEY", &cfg.cle)
            .json(&json!({ "q": q, "gl": "fr", "hl": "fr", "num": 8 }))
            .send()
            .await
            .ok()?,
        Fournisseur::Brave => {
            let chemin = if genre == "images" { "images" } else { "web" };
            client
                .get(format!(
                    "https://api.search.brave.com/res/v1/{chemin}/search"
                ))
                .query(&[("q", q), ("country", "fr"), ("count", "8")])
                .header("X-Subscription-Token", &cfg.cle)
                .header("Accept", "application/json")
                .send()
                .await
                .ok()?
        }
    };
    if !rep.status().is_success() {
        tracing::warn!("recherche Internet : réponse {}", rep.status());
        return None;
    }
    rep.json().await.ok()
}

/// Recherche web : titres, liens et extraits.
pub async fn chercher(cfg: &ConfigWeb, q: &str) -> Vec<ResultatWeb> {
    let Some(v) = requete(cfg, "search", q).await else {
        return vec![];
    };
    match cfg.fournisseur {
        Fournisseur::Serper => lire_serper(&v),
        Fournisseur::Brave => lire_brave(&v),
    }
}

/// Recherche d'images : adresses des photos trouvées.
pub async fn images(cfg: &ConfigWeb, q: &str) -> Vec<String> {
    requete(cfg, "images", q)
        .await
        .map(|v| lire_images(&v))
        .unwrap_or_default()
}

fn ip_publique(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            !(v.is_private()
                || v.is_loopback()
                || v.is_link_local()
                || v.is_unspecified()
                || v.is_broadcast()
                || v.octets()[0] == 100 && (v.octets()[1] & 0xC0) == 64)
        }
        IpAddr::V6(v) => {
            !(v.is_loopback()
                || v.is_unspecified()
                || (v.segments()[0] & 0xfe00) == 0xfc00
                || (v.segments()[0] & 0xffc0) == 0xfe80)
        }
    }
}

/// Refuse les adresses du réseau local (le serveur ne doit pas servir de relais).
fn adresse_publique(url: &reqwest::Url) -> bool {
    if !matches!(url.scheme(), "https" | "http") {
        return false;
    }
    match url.host() {
        Some(url::Host::Ipv4(ip)) => ip_publique(IpAddr::V4(ip)),
        Some(url::Host::Ipv6(ip)) => ip_publique(IpAddr::V6(ip)),
        Some(url::Host::Domain(d)) => {
            let d = d.to_ascii_lowercase();
            !(d == "localhost" || d.ends_with(".localhost") || d.ends_with(".local"))
        }
        None => false,
    }
}

/// Télécharge une photo (JPEG, PNG ou WebP, 3 Mo max.) depuis une adresse publique.
pub async fn telecharger_image(url: &str) -> Option<(Vec<u8>, &'static str)> {
    let u = reqwest::Url::parse(url).ok()?;
    if !adresse_publique(&u) {
        return None;
    }
    // Vérifie aussi l'adresse IP réelle du nom de domaine.
    let hote = u.host_str()?.to_string();
    let port = u.port_or_known_default()?;
    let ips = tokio::net::lookup_host((hote.as_str(), port)).await.ok()?;
    if ips.into_iter().any(|a| !ip_publique(a.ip())) {
        return None;
    }
    let mut rep = client(6)?.get(u).send().await.ok()?;
    if !rep.status().is_success() {
        return None;
    }
    if rep
        .content_length()
        .is_some_and(|l| l as usize > TAILLE_MAX_IMAGE)
    {
        return None;
    }
    let mut octets = Vec::new();
    while let Ok(Some(morceau)) = rep.chunk().await {
        octets.extend_from_slice(&morceau);
        if octets.len() > TAILLE_MAX_IMAGE {
            return None;
        }
    }
    let mime = type_image(&octets)?;
    Some((octets, mime))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lecture_des_reponses() {
        let s = json!({"organic":[{"title":"Disjoncteur Legrand 406773","link":"https://x.fr/a","snippet":"Disjoncteur 1P+N 16A"}],
                       "images":[{"imageUrl":"https://x.fr/i.jpg"}]});
        assert_eq!(lire_serper(&s)[0].extrait, "Disjoncteur 1P+N 16A");
        assert_eq!(lire_images(&s), ["https://x.fr/i.jpg"]);
        let b = json!({"web":{"results":[{"title":"T","url":"https://b.fr","description":"un <strong>mot</strong>"}]}});
        assert_eq!(lire_brave(&b)[0].extrait, "un mot");
        let bi = json!({"results":[{"properties":{"url":"https://b.fr/p.png"}}]});
        assert_eq!(lire_images(&bi), ["https://b.fr/p.png"]);
    }

    #[test]
    fn le_reseau_local_est_refuse() {
        let ok = |s: &str| adresse_publique(&reqwest::Url::parse(s).unwrap());
        assert!(ok("https://cdn.exemple.fr/a.jpg"));
        assert!(!ok("http://127.0.0.1/a.jpg"));
        assert!(!ok("http://192.168.1.10/a.jpg"));
        assert!(!ok("http://localhost:8443/"));
        assert!(!ok("file:///etc/passwd"));
        assert!(!ok("http://[::1]/"));
    }
}
