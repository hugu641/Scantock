//! Recherche sur Internet : donne à l'IA des informations fraîches sur une référence
//! et trouve des photos de produits.
//!
//! Par défaut, **sans clé ni inscription** : le serveur interroge directement les pages
//! de résultats de DuckDuckGo et de Bing, comme un navigateur, et en lit les liens,
//! extraits et images. En option (Réglages → Assistant IA), un service à clé :
//! - **Serper** (résultats Google) : <https://serper.dev> ;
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
    /// Pages de résultats DuckDuckGo et Bing, sans clé.
    Libre,
    Serper,
    Brave,
}

pub struct ConfigWeb {
    pub fournisseur: Fournisseur,
    pub cle: String,
}

/// Configuration de la recherche Internet, si l'administrateur l'a activée.
///
/// Activée par défaut (recherche libre) ; `web_fournisseur = "aucun"` la désactive.
pub async fn config(base: &Base) -> Option<ConfigWeb> {
    let r = base.reglages().await.ok()?;
    let cle = r
        .get("web_cle")
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let fournisseur = match r.get("web_fournisseur").map(String::as_str) {
        Some("aucun") => return None,
        Some("brave") if !cle.is_empty() => Fournisseur::Brave,
        Some("serper") if !cle.is_empty() => Fournisseur::Serper,
        _ => Fournisseur::Libre,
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
        Fournisseur::Libre => return None,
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
    if cfg.fournisseur == Fournisseur::Libre {
        return libre::chercher(q).await;
    }
    let Some(v) = requete(cfg, "search", q).await else {
        return libre::chercher(q).await;
    };
    let r = match cfg.fournisseur {
        Fournisseur::Serper => lire_serper(&v),
        _ => lire_brave(&v),
    };
    if r.is_empty() {
        libre::chercher(q).await
    } else {
        r
    }
}

/// Recherche d'images : adresses des photos trouvées.
pub async fn images(cfg: &ConfigWeb, q: &str) -> Vec<String> {
    let r = requete(cfg, "images", q)
        .await
        .map(|v| lire_images(&v))
        .unwrap_or_default();
    if r.is_empty() {
        libre::images(q).await
    } else {
        r
    }
}

/// Sources maison : sites de fournisseurs fouillés en premier.
///
/// Réglage `web_sources`, une ligne par site :
/// - `loma.ch` : fouillé pour toutes les références ;
/// - `TP = loma.ch` : seulement pour les codes qui commencent par « TP »
///   (espaces, points et tirets ignorés).
///
/// Pour chaque site retenu, Scantock interroge sa propre page de recherche (formats
/// courants des boutiques en ligne) et garde le passage qui contient la référence,
/// puis cherche aussi `site:… référence` sur les moteurs de recherche.
pub mod sources {
    use super::{adresse_publique, libre, ResultatWeb};

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Source {
        /// Préfixe de code (forme compacte, majuscules) ; vide : toutes les références.
        pub prefixe: String,
        /// Site, sans « https:// » ni chemin (ex. `loma.ch`).
        pub site: String,
    }

    /// Lettres et chiffres seulement, en majuscules : « TPF 0130.15 » → « TPF013015 ».
    pub fn compact(s: &str) -> String {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_uppercase)
            .collect()
    }

    fn site(s: &str) -> Option<String> {
        let s = s
            .trim()
            .trim_start_matches("https://")
            .trim_start_matches("http://");
        let hote = s
            .split(['/', '?', '#', ' '])
            .next()?
            .trim()
            .to_ascii_lowercase();
        let hote = hote.trim_start_matches("www.").to_string();
        (hote.contains('.')
            && hote
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || ".-".contains(c)))
        .then_some(hote)
    }

    /// Lit le réglage (lignes vides et commentaires « # » ignorés).
    pub fn lire(texte: &str) -> Vec<Source> {
        texte
            .lines()
            .filter_map(|l| {
                let l = l.trim();
                if l.is_empty() || l.starts_with('#') {
                    return None;
                }
                let (prefixe, adresse) = match l.split_once("->").or_else(|| l.split_once('=')) {
                    Some((p, a)) => (compact(p), a),
                    None => (String::new(), l),
                };
                Some(Source {
                    prefixe,
                    site: site(adresse)?,
                })
            })
            .collect()
    }

    /// Sites à fouiller pour cette référence (préfixe correspondant d'abord), 3 au plus.
    pub fn pour(texte: &str, reference: &str) -> Vec<String> {
        let code = compact(reference);
        let mut avec: Vec<String> = vec![];
        let mut sans: Vec<String> = vec![];
        for s in lire(texte) {
            if s.prefixe.is_empty() {
                sans.push(s.site);
            } else if !code.is_empty() && code.starts_with(&s.prefixe) {
                avec.push(s.site);
            }
        }
        avec.extend(sans);
        let mut vus = vec![];
        avec.retain(|s| {
            let nouveau = !vus.contains(s);
            vus.push(s.clone());
            nouveau
        });
        avec.truncate(3);
        avec
    }

    /// Texte lisible d'une page (scripts et styles retirés).
    fn texte_page(html: &str) -> String {
        let mut propre = String::with_capacity(html.len());
        let bas = html.to_ascii_lowercase();
        let mut i = 0;
        while i < html.len() {
            let suivant = ["<script", "<style", "<noscript", "<head", "<title"]
                .iter()
                .filter_map(|b| bas[i..].find(b).map(|p| (p + i, *b)))
                .min();
            match suivant {
                Some((p, b)) => {
                    propre.push_str(&html[i..p]);
                    let fin = format!("</{}", &b[1..]);
                    i = match bas[p..].find(&fin) {
                        Some(f) => bas[p + f..]
                            .find('>')
                            .map(|g| p + f + g + 1)
                            .unwrap_or(html.len()),
                        None => html.len(),
                    };
                }
                None => {
                    propre.push_str(&html[i..]);
                    break;
                }
            }
        }
        libre::texte(&propre.replace('<', " <"))
    }

    /// Passage d'environ 500 caractères autour de la première mention de la référence.
    pub fn passage(texte: &str, reference: &str) -> Option<String> {
        let cible = compact(reference);
        if cible.chars().count() < 3 {
            return None;
        }
        // Forme compacte avec, pour chaque caractère, sa position dans le texte d'origine.
        let caracteres: Vec<char> = texte.chars().collect();
        let mut compacte = String::new();
        let mut positions = vec![];
        for (i, c) in caracteres.iter().enumerate() {
            if c.is_alphanumeric() {
                for m in c.to_uppercase() {
                    compacte.push(m);
                    positions.push(i);
                }
            }
        }
        // Les pages de recherche répètent la question (« Résultats pour … ») : ces
        // mentions-là ne prouvent rien et sont ignorées.
        const ECHO: [&str; 10] = [
            "recherch",
            "search",
            "resultat",
            "résultat",
            "result",
            "suche",
            "ergebnis",
            "risultat",
            "aucun",
            "keine",
        ];
        let autour = |debut: usize, fin: usize| -> String {
            caracteres[debut.min(caracteres.len())..fin.min(caracteres.len())]
                .iter()
                .collect::<String>()
                .to_lowercase()
        };
        let mut depart = 0;
        while let Some(o) = compacte[depart..].find(&cible) {
            let octet = depart + o;
            depart = octet + cible.len();
            let rang = compacte[..octet].chars().count();
            let p = positions[rang];
            let p_fin = positions[rang + cible.chars().count() - 1] + 1;
            let avant = autour(p.saturating_sub(50), p);
            let apres = autour(p_fin, p_fin + 40);
            if ECHO.iter().any(|e| avant.contains(e))
                || ["aucun", "no result", "keine", "0 résultat", "0 result"]
                    .iter()
                    .any(|e| apres.contains(e))
            {
                continue;
            }
            let debut = p.saturating_sub(150);
            let fin = (p + 350).min(caracteres.len());
            return Some(
                caracteres[debut..fin]
                    .iter()
                    .collect::<String>()
                    .trim()
                    .to_string(),
            );
        }
        None
    }

    /// Adresses de recherche des boutiques en ligne courantes.
    fn pages_de_recherche(site: &str, q: &str) -> Vec<String> {
        let q = url::form_urlencoded::byte_serialize(q.as_bytes()).collect::<String>();
        vec![
            // Shopify, Squarespace, Magento, Wix…
            format!("https://{site}/search?q={q}"),
            // WooCommerce / WordPress
            format!("https://{site}/?s={q}&post_type=product"),
            // PrestaShop
            format!("https://{site}/recherche?controller=search&s={q}"),
            // Magento
            format!("https://{site}/catalogsearch/result/?q={q}"),
        ]
    }

    /// Fouille un site : sa page de recherche, puis les moteurs (`site:`).
    async fn fouiller(site: String, reference: String, q: String) -> Vec<ResultatWeb> {
        let mut r = vec![];
        if let Some(c) = libre::client() {
            for (adresse, variante) in pages_de_recherche(&site, &reference)
                .into_iter()
                .chain(pages_de_recherche(&site, &compact(&reference)))
                .zip(0..)
            {
                // La forme compacte n'est essayée que si elle diffère.
                if variante >= 4 && compact(&reference) == reference {
                    break;
                }
                let Ok(u) = reqwest::Url::parse(&adresse) else {
                    continue;
                };
                if !adresse_publique(&u) {
                    continue;
                }
                let Some(html) = libre::page(c.get(u)).await else {
                    continue;
                };
                if let Some(extrait) = passage(&texte_page(&html), &reference) {
                    r.push(ResultatWeb {
                        titre: format!("Source fournisseur {site} (recherche du site)"),
                        url: adresse,
                        extrait,
                    });
                    break;
                }
            }
        }
        let trouves = libre::chercher(&format!("site:{site} {q}")).await;
        r.extend(
            trouves
                .into_iter()
                .filter(|w| {
                    // La référence entière doit figurer dans le résultat.
                    let complet = compact(&format!("{} {} {}", w.titre, w.extrait, w.url));
                    (reference.trim().is_empty() || complet.contains(&compact(&reference)))
                        && reqwest::Url::parse(&w.url)
                            .ok()
                            .and_then(|u| {
                                u.host_str()
                                    .map(|h| h.trim_start_matches("www.").ends_with(&site))
                            })
                            .unwrap_or(false)
                })
                .take(3)
                .map(|mut w| {
                    w.titre = format!("Source fournisseur {site} : {}", w.titre);
                    w
                }),
        );
        r
    }

    /// Résultats des sources maison pour une référence (vide si aucune ne s'applique).
    pub async fn chercher(reglage: &str, reference: &str, q: &str) -> Vec<ResultatWeb> {
        let sites = pour(reglage, reference);
        if sites.is_empty() {
            return vec![];
        }
        let taches = sites
            .into_iter()
            .map(|s| fouiller(s, reference.to_string(), q.to_string()));
        futures_util::future::join_all(taches)
            .await
            .into_iter()
            .flatten()
            .collect()
    }
}

/// Recherche sans clé : lecture des pages de résultats publiques.
pub mod libre {
    use super::{adresse_publique, ResultatWeb};
    use base64ct::{Base64UrlUnpadded, Encoding as _};
    use std::time::Duration;

    /// Navigateur ordinaire : certains moteurs refusent les robots inconnus.
    const NAVIGATEUR: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                              (KHTML, like Gecko) Chrome/124.0 Safari/537.36";

    pub(super) fn client() -> Option<reqwest::Client> {
        let _ = rustls::crypto::ring::default_provider().install_default();
        reqwest::Client::builder()
            .timeout(Duration::from_secs(8))
            .user_agent(NAVIGATEUR)
            .build()
            .ok()
    }

    pub(super) async fn page(req: reqwest::RequestBuilder) -> Option<String> {
        let rep = req
            .header("Accept-Language", "fr-FR,fr;q=0.9")
            .send()
            .await
            .ok()?;
        if !rep.status().is_success() {
            tracing::warn!("recherche Internet : réponse {}", rep.status());
            return None;
        }
        rep.text().await.ok()
    }

    /// Recherche web : DuckDuckGo (deux versions), puis Bing (page et flux RSS).
    /// Le premier moteur qui renvoie des résultats en rapport avec la recherche gagne.
    pub async fn chercher(q: &str) -> Vec<ResultatWeb> {
        let Some(c) = client() else {
            return vec![];
        };
        let essais = [
            c.post("https://html.duckduckgo.com/html/")
                .form(&[("q", q), ("kl", "fr-fr")]),
            c.get("https://lite.duckduckgo.com/lite/")
                .query(&[("q", q), ("kl", "fr-fr")]),
            c.get("https://www.bing.com/search").query(&[
                ("q", q),
                ("setlang", "fr"),
                ("cc", "FR"),
            ]),
            c.get("https://www.bing.com/search").query(&[
                ("q", q),
                ("format", "rss"),
                ("setlang", "fr"),
                ("cc", "FR"),
            ]),
        ];
        for (n, req) in essais.into_iter().enumerate() {
            let Some(html) = page(req).await else {
                continue;
            };
            let bruts = match n {
                0 | 1 => lire_duckduckgo(&html),
                2 => lire_bing(&html),
                _ => lire_rss(&html),
            };
            let r = pertinents(q, bruts);
            if !r.is_empty() {
                return r;
            }
        }
        vec![]
    }

    /// Mots significatifs d'un texte (minuscules, sans accents).
    fn mots(texte: &str) -> Vec<String> {
        scantock_core::import_fichier::normaliser(texte)
            .split(|c: char| !c.is_alphanumeric())
            .filter(|m| m.chars().count() >= 3)
            .map(String::from)
            .collect()
    }

    /// Ne garde que les résultats qui parlent de la recherche (un moteur qui se méfie
    /// d'un robot renvoie parfois des pages sans rapport).
    pub fn pertinents(q: &str, resultats: Vec<ResultatWeb>) -> Vec<ResultatWeb> {
        let cherches = mots(q);
        if cherches.is_empty() {
            return resultats;
        }
        // Les mots avec des chiffres (références, codes) suffisent ; sinon il en faut la moitié.
        let besoin = cherches.len().div_ceil(2);
        resultats
            .into_iter()
            .filter(|r| {
                let m = mots(&format!("{} {} {}", r.titre, r.extrait, r.url));
                let communs: Vec<&String> = cherches.iter().filter(|c| m.contains(c)).collect();
                communs
                    .iter()
                    .any(|c| c.chars().any(|x| x.is_ascii_digit()))
                    || communs.len() >= besoin
            })
            .collect()
    }

    /// Recherche d'images : Bing Images (qui renvoie parfois une page vide : on
    /// réessaie), puis DuckDuckGo Images.
    pub async fn images(q: &str) -> Vec<String> {
        let Some(c) = client() else {
            return vec![];
        };
        for essai in 0..3 {
            // Une fois sur deux avec l'en-tête de langue : Bing varie sa page.
            let mut req = c
                .get("https://www.bing.com/images/search")
                .query(&[("q", q), ("first", "1")]);
            if essai % 2 == 1 {
                req = req.header("Accept-Language", "fr-FR,fr;q=0.9");
            }
            let html = match req.send().await {
                Ok(r) if r.status().is_success() => r.text().await.ok(),
                _ => None,
            };
            if let Some(html) = html {
                let r = images_pertinentes(q, lire_images_bing(&html));
                if !r.is_empty() {
                    return r;
                }
            }
        }
        images_pertinentes(q, images_duckduckgo(&c, q).await)
    }

    /// Image trouvée : adresse du fichier et texte qui la décrit (titre, page d'origine).
    #[derive(Debug, Clone, PartialEq)]
    pub struct Image {
        pub url: String,
        pub contexte: String,
    }

    /// Ne garde que les images dont le titre ou la page parlent de la recherche.
    pub fn images_pertinentes(q: &str, images: Vec<Image>) -> Vec<String> {
        let comme_resultats = images
            .into_iter()
            .map(|i| ResultatWeb {
                titre: i.contexte,
                url: i.url,
                extrait: String::new(),
            })
            .collect();
        pertinents(q, comme_resultats)
            .into_iter()
            .map(|r| r.url)
            .take(12)
            .collect()
    }

    /// DuckDuckGo Images : un jeton `vqd` lu sur la page de recherche, puis le JSON.
    async fn images_duckduckgo(c: &reqwest::Client, q: &str) -> Vec<Image> {
        let Some(html) = page(c.get("https://duckduckgo.com/").query(&[
            ("q", q),
            ("iax", "images"),
            ("ia", "images"),
        ]))
        .await
        else {
            return vec![];
        };
        let Some(vqd) = jeton_vqd(&html) else {
            return vec![];
        };
        let Ok(rep) = c
            .get("https://duckduckgo.com/i.js")
            .query(&[
                ("l", "fr-fr"),
                ("o", "json"),
                ("q", q),
                ("vqd", vqd.as_str()),
                ("p", "1"),
            ])
            .header("Referer", "https://duckduckgo.com/")
            .send()
            .await
        else {
            return vec![];
        };
        let Ok(v) = rep.json::<serde_json::Value>().await else {
            return vec![];
        };
        v["results"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| {
                let url = r["image"].as_str()?.to_string();
                let ok = reqwest::Url::parse(&url)
                    .map(|x| adresse_publique(&x))
                    .unwrap_or(false);
                ok.then(|| Image {
                    contexte: format!(
                        "{} {}",
                        r["title"].as_str().unwrap_or(""),
                        r["url"].as_str().unwrap_or("")
                    ),
                    url,
                })
            })
            .take(30)
            .collect()
    }

    /// Jeton `vqd` de la page DuckDuckGo (`vqd="4-…"` ou `vqd=4-…&`).
    pub fn jeton_vqd(html: &str) -> Option<String> {
        let i = html.find("vqd=")? + 4;
        let jeton: String = html[i..]
            .trim_start_matches(['"', '\''])
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        (jeton.len() > 5).then_some(jeton)
    }

    /// Décode les entités HTML courantes.
    pub fn entites(s: &str) -> String {
        let mut sortie = String::with_capacity(s.len());
        let mut reste = s;
        while let Some(i) = reste.find('&') {
            sortie.push_str(&reste[..i]);
            reste = &reste[i..];
            let Some(fin) = reste
                .char_indices()
                .take(12)
                .find(|(_, c)| *c == ';')
                .map(|(i, _)| i)
            else {
                sortie.push('&');
                reste = &reste[1..];
                continue;
            };
            let nom = &reste[1..fin];
            let c = match nom {
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "nbsp" => Some(' '),
                _ if nom.starts_with("#x") || nom.starts_with("#X") => {
                    u32::from_str_radix(&nom[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if nom.starts_with('#') => nom[1..].parse().ok().and_then(char::from_u32),
                _ => None,
            };
            match c {
                Some(c) => {
                    sortie.push(c);
                    reste = &reste[fin + 1..];
                }
                None => {
                    sortie.push('&');
                    reste = &reste[1..];
                }
            }
        }
        sortie.push_str(reste);
        sortie
    }

    /// Texte d'un fragment HTML (balises retirées, espaces normalisés).
    pub fn texte(html: &str) -> String {
        let mut sortie = String::new();
        let mut dans_balise = false;
        for c in html.chars() {
            match c {
                '<' => dans_balise = true,
                '>' => dans_balise = false,
                _ if !dans_balise => sortie.push(c),
                _ => {}
            }
        }
        entites(&sortie)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Valeur d'un attribut dans une balise ouvrante.
    fn attribut(balise: &str, nom: &str) -> Option<String> {
        let motif = format!("{nom}=\"");
        let i = balise.find(&motif)? + motif.len();
        let fin = balise[i..].find('"')?;
        Some(entites(&balise[i..i + fin]))
    }

    /// Valeur d'un paramètre d'une adresse.
    fn parametre(url: &str, nom: &str) -> Option<String> {
        let u = reqwest::Url::parse(url).ok()?;
        u.query_pairs()
            .find(|(k, _)| k == nom)
            .map(|(_, v)| v.into_owned())
    }

    fn resultat(titre: String, url: String, extrait: String) -> Option<ResultatWeb> {
        let ok = reqwest::Url::parse(&url)
            .map(|u| adresse_publique(&u))
            .unwrap_or(false);
        (ok && !titre.is_empty()).then_some(ResultatWeb {
            titre,
            url,
            extrait,
        })
    }

    /// Résultats des pages HTML de DuckDuckGo (version classique et « lite ») : chaque
    /// lien de résultat passe par `duckduckgo.com/l/?uddg=<adresse>`.
    pub fn lire_duckduckgo(html: &str) -> Vec<ResultatWeb> {
        let mut sortie = vec![];
        let mut reste = html;
        while let Some(i) = reste.find("<a ") {
            reste = &reste[i..];
            let fin_balise = reste.find('>').unwrap_or(reste.len() - 1);
            let balise = &reste[..fin_balise];
            reste = &reste[fin_balise + 1..];
            let Some(lien) = attribut(balise, "href") else {
                continue;
            };
            if !lien.contains("uddg=") || balise.contains("snippet") {
                continue;
            }
            let lien = if lien.starts_with("//") {
                format!("https:{lien}")
            } else {
                lien
            };
            let url = parametre(&lien, "uddg").unwrap_or_default();
            let titre = texte(&reste[..reste.find("</a>").unwrap_or(reste.len())]);
            // L'extrait suit, avant le résultat suivant.
            let suivant = reste.find("uddg=").unwrap_or(reste.len());
            let extrait = reste[..suivant]
                .find("snippet")
                .map(|j| {
                    let s = &reste[j..suivant];
                    let d = s.find('>').map(|x| x + 1).unwrap_or(0);
                    let f = ["</a>", "</td>", "</div>"]
                        .iter()
                        .filter_map(|m| s[d..].find(m))
                        .min()
                        .unwrap_or(s.len() - d);
                    texte(&s[d..d + f])
                })
                .unwrap_or_default();
            if url.contains("duckduckgo.com/y.js") || lien.contains("duckduckgo.com/y.js") {
                continue; // publicité
            }
            if let Some(r) = resultat(titre, url, extrait) {
                if !sortie.iter().any(|x: &ResultatWeb| x.url == r.url) {
                    sortie.push(r);
                }
            }
            if sortie.len() >= 8 {
                break;
            }
        }
        sortie
    }

    /// Résultats du flux RSS de Bing.
    pub fn lire_rss(xml: &str) -> Vec<ResultatWeb> {
        let champ = |bloc: &str, nom: &str| {
            let (o, f) = (format!("<{nom}>"), format!("</{nom}>"));
            bloc.find(&o)
                .and_then(|i| {
                    let d = i + o.len();
                    bloc[d..].find(&f).map(|j| texte(&bloc[d..d + j]))
                })
                .unwrap_or_default()
        };
        xml.split("<item>")
            .skip(1)
            .filter_map(|b| resultat(champ(b, "title"), champ(b, "link"), champ(b, "description")))
            .filter(|r| {
                reqwest::Url::parse(&r.url)
                    .ok()
                    .and_then(|u| u.host_str().map(|h| !h.ends_with("bing.com")))
                    .unwrap_or(false)
            })
            .take(8)
            .collect()
    }

    /// Adresse réelle d'un lien de suivi Bing (`/ck/a?…&u=a1<base64>`).
    fn lien_bing(lien: &str) -> String {
        if lien.contains("bing.com/ck/a") {
            if let Some(u) = parametre(lien, "u") {
                if let Some(b) = u.strip_prefix("a1") {
                    if let Ok(o) = Base64UrlUnpadded::decode_vec(b.trim_end_matches('=')) {
                        if let Ok(s) = String::from_utf8(o) {
                            return s;
                        }
                    }
                }
            }
        }
        lien.to_string()
    }

    /// Résultats de la page HTML de Bing.
    pub fn lire_bing(html: &str) -> Vec<ResultatWeb> {
        let mut sortie = vec![];
        for bloc in html.split("<li class=\"b_algo\"").skip(1) {
            let bloc = &bloc[..bloc.find("</li>").unwrap_or(bloc.len())];
            let Some(h2) = bloc.find("<h2") else {
                continue;
            };
            let h = &bloc[h2..];
            let Some(a) = h.find("<a ") else {
                continue;
            };
            let balise = &h[a..a + h[a..].find('>').unwrap_or(0)];
            let Some(lien) = attribut(balise, "href") else {
                continue;
            };
            let debut_titre = a + balise.len() + 1;
            let titre = texte(
                &h[debut_titre.min(h.len())
                    ..h.find("</a>")
                        .unwrap_or(h.len())
                        .max(debut_titre.min(h.len()))],
            );
            let extrait = bloc
                .find("<p")
                .map(|i| {
                    let s = &bloc[i..];
                    let d = s.find('>').map(|x| x + 1).unwrap_or(0);
                    texte(&s[d..d + s[d..].find("</p>").unwrap_or(s.len() - d)])
                })
                .unwrap_or_default();
            if let Some(r) = resultat(titre, lien_bing(&lien), extrait) {
                sortie.push(r);
            }
            if sortie.len() >= 8 {
                break;
            }
        }
        sortie
    }

    /// Images de la page Bing Images : chaque vignette porte un attribut `m` en JSON
    /// (`murl` : image, `purl` : page d'origine, `t` : titre).
    pub fn lire_images_bing(html: &str) -> Vec<Image> {
        let mut sortie: Vec<Image> = vec![];
        for morceau in html.split(" m=\"").skip(1) {
            let Some(f) = morceau.find('"') else {
                continue;
            };
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&entites(&morceau[..f])) else {
                continue;
            };
            let Some(url) = v["murl"].as_str().map(String::from) else {
                continue;
            };
            let ok = reqwest::Url::parse(&url)
                .map(|u| adresse_publique(&u))
                .unwrap_or(false);
            if ok && !sortie.iter().any(|i| i.url == url) {
                let texte = |c: &str| v[c].as_str().unwrap_or("").to_string();
                sortie.push(Image {
                    contexte: format!("{} {} {}", texte("t"), texte("desc"), texte("purl")),
                    url,
                });
            }
            if sortie.len() >= 30 {
                break;
            }
        }
        sortie
    }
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
    fn lecture_des_pages_de_resultats_sans_cle() {
        let ddg = r#"<div class="result results_links"><h2 class="result__title">
            <a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fwww.gamma-tec.fr%2Fformalu&amp;rut=abc">Formalu <b>Evolution</b> &amp; co</a></h2>
            <a class="result__snippet" href="x">Plaque de gravure bicolore <b>1,6 mm</b></a></div>
            <div class="result result--ad"><a class="result__a" href="//duckduckgo.com/y.js?ad=1">Pub</a></div>
            <div class="result"><a class="result__a" href="http://192.168.1.2/">Local</a></div>"#;
        let r = libre::lire_duckduckgo(ddg);
        assert_eq!(r.len(), 1, "{r:?}");
        assert_eq!(r[0].url, "https://www.gamma-tec.fr/formalu");
        assert_eq!(r[0].titre, "Formalu Evolution & co");
        assert_eq!(r[0].extrait, "Plaque de gravure bicolore 1,6 mm");

        let bing = r#"<ol><li class="b_algo" data-x="1"><h2><a href="https://www.bing.com/ck/a?!&amp;p=1&amp;u=a1aHR0cHM6Ly9leGVtcGxlLmZyL3BsYXF1ZQ&amp;ntb=1" h="ID">Plaque <strong>Formalu</strong></a></h2>
            <div class="b_caption"><p class="b_lineclamp2">Épaisseur 1,6&nbsp;mm</p></div></li>
            <li class="b_algo"><h2><a href="https://direct.fr/p">Direct</a></h2><p>Texte</p></li></ol>"#;
        let r = libre::lire_bing(bing);
        assert_eq!(r.len(), 2, "{r:?}");
        assert_eq!(r[0].url, "https://exemple.fr/plaque");
        assert_eq!(r[0].titre, "Plaque Formalu");
        assert_eq!(r[0].extrait, "Épaisseur 1,6 mm");
        assert_eq!(r[1].url, "https://direct.fr/p");

        let images = r#"<a class="iusc" m="{&quot;cid&quot;:&quot;1&quot;,&quot;murl&quot;:&quot;https://cdn.exemple.fr/plaque.jpg&quot;,&quot;turl&quot;:&quot;x&quot;}"></a>
            <a class="iusc" m="{&quot;murl&quot;:&quot;http://10.0.0.1/a.jpg&quot;}"></a>"#;
        let img = libre::lire_images_bing(images);
        assert_eq!(img.len(), 1);
        assert_eq!(img[0].url, "https://cdn.exemple.fr/plaque.jpg");
        let img = libre::lire_images_bing(
            r#"<a class="iusc" m="{&quot;t&quot;:&quot;Plaque Formalu Evolution&quot;,&quot;purl&quot;:&quot;https://gamma-tec.fr/p&quot;,&quot;murl&quot;:&quot;https://gamma-tec.fr/a.jpg&quot;}"></a>
            <a class="iusc" m="{&quot;t&quot;:&quot;Chat mignon&quot;,&quot;murl&quot;:&quot;https://pixabay.com/chat.jpg&quot;}"></a>"#,
        );
        assert_eq!(
            libre::images_pertinentes("Formalu Evolution", img),
            ["https://gamma-tec.fr/a.jpg"]
        );
        assert_eq!(libre::entites("a&#39;b &#x41; &amp;amp;"), "a'b A &amp;");
        assert_eq!(libre::entites("&a…é; ok"), "&a…é; ok");
        assert_eq!(
            libre::jeton_vqd("x vqd=\"4-1234567_ab\" y").as_deref(),
            Some("4-1234567_ab")
        );

        let lite = r#"<tr><td><a rel="nofollow" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fwww.legrand.fr%2F406773&amp;rut=x" class='result-link'>Disjoncteur DX3 406773</a></td></tr>
            <tr><td class='result-snippet'>Disjoncteur <b>16A</b> courbe C</td></tr>"#;
        let r = libre::lire_duckduckgo(lite);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].extrait, "Disjoncteur 16A courbe C");

        let rss = "<rss><channel><item><title>Bing : x</title><link>http://www.bing.com:80/search?q=x</link></item>\
            <item><title>Legrand 406773</title><link>https://www.legrand.fr/406773</link><description>DX3</description></item></channel></rss>";
        assert_eq!(libre::lire_rss(rss).len(), 1);

        // Résultats sans rapport (moteur méfiant) : écartés.
        let bruit = vec![
            ResultatWeb {
                titre: "Calculatrice en ligne".into(),
                url: "https://calc.com/".into(),
                extrait: "".into(),
            },
            ResultatWeb {
                titre: "Disjoncteur Legrand".into(),
                url: "https://l.fr/406773".into(),
                extrait: "".into(),
            },
        ];
        let r = libre::pertinents("disjoncteur legrand 406773", bruit);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].titre, "Disjoncteur Legrand");
    }

    #[test]
    fn sources_maison_par_prefixe() {
        use super::sources::{compact, lire, passage, pour, Source};
        let reglage = "# fournisseurs\nTP = https://www.loma.ch/fr/\ngravure-pro.fr\nSAX -> shop.example.com\npas un site\n";
        assert_eq!(
            lire(reglage),
            vec![
                Source {
                    prefixe: "TP".into(),
                    site: "loma.ch".into()
                },
                Source {
                    prefixe: String::new(),
                    site: "gravure-pro.fr".into()
                },
                Source {
                    prefixe: "SAX".into(),
                    site: "shop.example.com".into()
                },
            ]
        );
        assert_eq!(compact("TPF 0130.15"), "TPF013015");
        // Le site du préfixe passe en premier, les sites généraux ensuite.
        assert_eq!(
            pour(reglage, "TPF 0130.15"),
            vec!["loma.ch", "gravure-pro.fr"]
        );
        assert_eq!(
            pour(reglage, "tp-f 0130"),
            vec!["loma.ch", "gravure-pro.fr"]
        );
        assert_eq!(pour(reglage, "3017620422003"), vec!["gravure-pro.fr"]);
        assert!(pour("", "TPF").is_empty());
        let page = "Accueil Produits … Transpli rouge/blanc 610 x 300 x 1,5 mm Réf. TPF0130.15 CHF 24.90 Ajouter au panier";
        let extrait = passage(page, "TPF 0130.15").expect("trouvé");
        assert!(
            extrait.contains("Transpli") && extrait.contains("CHF 24.90"),
            "{extrait}"
        );
        assert!(passage(page, "TPF 0999").is_none());
        // Simple écho de la question : ignoré.
        assert!(passage(
            "Résultats de recherche pour « TPF 0130.15 » : aucun article",
            "TPF 0130.15"
        )
        .is_none());
        assert!(passage("Search: TPF0130.15 — no results", "TPF 0130.15").is_none());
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
