//! Assistant IA facultatif, via n'importe quel service compatible OpenAI (Google
//! Gemini, Groq, OpenRouter, Ollama sur votre PC…), avec VOTRE clé :
//! - conseils de réapprovisionnement d'après les prévisions de consommation ;
//! - lecture des documents importés (PDF, Word, photos de bons de livraison) ;
//! - fiches d'articles et catégories proposées (voir `fiche.rs`).
//!
//! Rien n'est envoyé tant que l'administrateur n'a pas renseigné l'adresse, le
//! modèle et la clé dans les réglages. Pour les conseils, seules des statistiques
//! sont transmises ; pour un import, le contenu du fichier que vous envoyez.

use std::time::Duration;

use serde_json::json;

use scantock_core::previsions::{Niveau, Prevision};
use scantock_core::Base;

/// Nombre maximal d'articles transmis à l'IA.
const MAX_ARTICLES: usize = 40;

fn nombre(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0')
        .trim_end_matches('.')
        .replace('.', ",")
}

/// Texte décrivant la situation, à partir des prévisions.
pub fn resume(previsions: &[Prevision]) -> String {
    previsions
        .iter()
        .filter(|p| p.niveau != Niveau::Ok || p.a_racheter > 0.0)
        .take(MAX_ARTICLES)
        .map(|p| {
            let reste = match p.jours_restants {
                Some(j) => format!("{} jours de stock", nombre(j)),
                None => "pas de sortie récente".to_string(),
            };
            format!(
                "- {} : reste {} {} (seuil {}), sorties 30 j : {} {} (≈ {}/jour), {}",
                p.nom,
                nombre(p.quantite),
                p.unite,
                nombre(p.seuil_min),
                nombre(p.sorties),
                p.unite,
                nombre(p.par_jour),
                reste
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Réglages de l'IA renseignés par l'administrateur.
pub struct ConfigIa {
    pub url: String,
    pub modele: String,
    pub cle: Option<String>,
    /// Base où enregistrer le modèle de remplacement si le modèle choisi a été retiré.
    pub base: Option<Base>,
}

/// Configuration de l'IA, ou message expliquant ce qui manque.
pub async fn config(base: &Base) -> Result<ConfigIa, String> {
    let r = base.reglages().await.map_err(|e| e.to_string())?;
    let lire = |cle: &str| {
        r.get(cle)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let (Some(url), Some(modele)) = (lire("ia_url"), lire("ia_modele")) else {
        return Err("L'assistant IA n'est pas configuré (Réglages → Assistant IA)".into());
    };
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Adresse de l'IA invalide".into());
    }
    Ok(ConfigIa {
        url,
        modele,
        cle: lire("ia_cle"),
        base: Some(base.clone()),
    })
}

/// Envoie une conversation à l'IA et renvoie sa réponse (texte).
///
/// `messages` suit le format OpenAI (`role` / `content`), images comprises.
pub async fn discuter(
    cfg: &ConfigIa,
    messages: Vec<serde_json::Value>,
    temperature: f64,
    delai: Duration,
) -> Result<String, String> {
    match envoyer(cfg, &cfg.modele, &messages, temperature, delai).await {
        Err(Echec::ModeleAbsent(detail)) => {
            // Le fournisseur a retiré ce modèle : on en choisit un autre parmi ceux
            // qu'il propose, on l'enregistre et on réessaie une fois.
            let remplacant = match lister_modeles(&cfg.url, cfg.cle.as_deref()).await {
                Ok(liste) => meilleur_modele(&cfg.url, &cfg.modele, &liste),
                Err(_) => None,
            };
            let Some(nouveau) = remplacant.filter(|m| *m != cfg.modele) else {
                return Err(format!(
                    "Le modèle « {} » n'est pas disponible chez ce fournisseur ({detail}). \
                     Réglages → Assistant IA → « Voir les modèles disponibles ».",
                    cfg.modele
                ));
            };
            tracing::warn!(
                "IA : modèle « {} » indisponible, remplacé par « {nouveau} »",
                cfg.modele
            );
            if let Some(base) = &cfg.base {
                let _ = base.ecrire_reglage("ia_modele", &nouveau).await;
            }
            envoyer(cfg, &nouveau, &messages, temperature, delai)
                .await
                .map_err(Echec::texte)
        }
        r => r.map_err(Echec::texte),
    }
}

enum Echec {
    /// Le modèle demandé n'existe pas (ou plus) chez ce fournisseur.
    ModeleAbsent(String),
    Autre(String),
}

impl Echec {
    fn texte(self) -> String {
        match self {
            Echec::ModeleAbsent(d) => format!("Modèle indisponible : {d}"),
            Echec::Autre(t) => t,
        }
    }
}

/// Le message d'erreur du fournisseur signale un modèle inconnu ou retiré.
fn modele_absent(statut: u16, detail: &str) -> bool {
    let d = detail.to_lowercase();
    (statut == 404 || statut == 400)
        && d.contains("model")
        && (d.contains("not exist")
            || d.contains("not found")
            || d.contains("decommissioned")
            || d.contains("deprecated")
            || d.contains("no longer")
            || d.contains("not supported")
            || d.contains("do not have access")
            || d.contains("don't have access")
            || d.contains("is not available"))
}

/// Modèles proposés par le fournisseur (`GET <adresse>/models`), triés.
pub async fn lister_modeles(url: &str, cle: Option<&str>) -> Result<Vec<String>, String> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;
    let mut req = client.get(format!("{}/models", url.trim_end_matches('/')));
    if let Some(c) = cle.filter(|c| !c.is_empty()) {
        req = req.bearer_auth(c);
    }
    let rep = req
        .send()
        .await
        .map_err(|e| format!("Service injoignable : {e}"))?;
    let statut = rep.status();
    let v: serde_json::Value = rep.json().await.unwrap_or_default();
    if !statut.is_success() {
        let detail = v["error"]["message"]
            .as_str()
            .or_else(|| v[0]["error"]["message"].as_str())
            .unwrap_or("erreur inconnue");
        return Err(if statut.as_u16() == 401 || statut.as_u16() == 403 {
            format!("Clé refusée par le service ({statut}) : vérifiez la clé API")
        } else {
            format!("Le service a répondu {statut} : {detail}")
        });
    }
    let mut liste: Vec<String> = v["data"]
        .as_array()
        .or_else(|| v["models"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|m| m["id"].as_str().or_else(|| m["name"].as_str()))
        .map(|id| id.trim_start_matches("models/").to_string())
        .filter(|id| modele_de_discussion(id))
        .collect();
    liste.sort();
    liste.dedup();
    Ok(liste)
}

/// Écarte les modèles qui ne discutent pas (voix, images, intégration…).
fn modele_de_discussion(id: &str) -> bool {
    let i = id.to_lowercase();
    ![
        "whisper",
        "tts",
        "embed",
        "guard",
        "imagen",
        "veo",
        "aqa",
        "dall-e",
        "moderation",
        "playai",
        "orpheus",
        "distil-whisper",
        "image-generation",
        "native-audio",
        "-live",
    ]
    .iter()
    .any(|m| i.contains(m))
}

/// Meilleur modèle disponible pour ce fournisseur. `actuel` (le modèle voulu) oriente
/// le choix : un modèle « compound » (avec recherche web) est remplacé par un autre
/// « compound » s'il en existe.
pub fn meilleur_modele(url: &str, actuel: &str, disponibles: &[String]) -> Option<String> {
    if disponibles.is_empty() {
        return None;
    }
    if disponibles.iter().any(|m| m == actuel) {
        return Some(actuel.to_string());
    }
    let u = url.to_lowercase();
    let preferes: &[&str] = if u.contains("groq") {
        if actuel.contains("compound") {
            &[
                "groq/compound",
                "compound-beta",
                "groq/compound-mini",
                "compound-beta-mini",
            ]
        } else {
            &[
                "llama-3.3-70b-versatile",
                "openai/gpt-oss-120b",
                "meta-llama/llama-4-maverick-17b-128e-instruct",
                "meta-llama/llama-4-scout-17b-16e-instruct",
                "moonshotai/kimi-k2-instruct",
                "qwen/qwen3-32b",
                "openai/gpt-oss-20b",
                "llama-3.1-8b-instant",
            ]
        }
    } else if u.contains("generativelanguage") || u.contains("gemini") {
        &[
            "gemini-flash-latest",
            "gemini-2.5-flash",
            "gemini-2.5-flash-lite",
            "gemini-flash-lite-latest",
            "gemini-2.0-flash",
        ]
    } else {
        &[]
    };
    // 1. Préférence connue ; 2. même famille (mots communs avec le modèle voulu) ;
    // 3. premier modèle de la liste.
    for p in preferes {
        if let Some(m) = disponibles.iter().find(|m| m.as_str() == *p) {
            return Some(m.clone());
        }
    }
    let mots = |s: &str| -> Vec<String> {
        s.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|m| m.len() > 1)
            .map(String::from)
            .collect()
    };
    let voulus = mots(actuel);
    let (meilleur, score) = disponibles
        .iter()
        .map(|m| (m, mots(m).iter().filter(|x| voulus.contains(x)).count()))
        .max_by_key(|(_, n)| *n)?;
    if score > 0 {
        return Some(meilleur.clone());
    }
    // Pour Gemini et Groq, une famille stable vaut mieux que le premier venu.
    for famille in ["flash", "llama", "gpt", "qwen", "mistral"] {
        if let Some(m) = disponibles.iter().find(|m| m.contains(famille)) {
            return Some(m.clone());
        }
    }
    disponibles.first().cloned()
}

async fn envoyer(
    cfg: &ConfigIa,
    modele: &str,
    messages: &[serde_json::Value],
    temperature: f64,
    delai: Duration,
) -> Result<String, Echec> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::Client::builder()
        .timeout(delai)
        .build()
        .map_err(|e| Echec::Autre(e.to_string()))?;
    let adresse = format!("{}/chat/completions", cfg.url.trim_end_matches('/'));
    let mut req = client.post(adresse).json(&json!({
        "model": modele,
        "temperature": temperature,
        "messages": messages,
    }));
    if let Some(c) = &cfg.cle {
        req = req.bearer_auth(c);
    }
    let rep = req.send().await.map_err(|e| {
        Echec::Autre(if e.is_timeout() {
            "L'IA a mis trop de temps à répondre".to_string()
        } else {
            format!("IA injoignable : {e}")
        })
    })?;
    let statut = rep.status();
    let corps: serde_json::Value = rep
        .json()
        .await
        .map_err(|e| Echec::Autre(format!("Réponse de l'IA illisible : {e}")))?;
    if !statut.is_success() {
        let detail = corps["error"]["message"]
            .as_str()
            .or_else(|| corps[0]["error"]["message"].as_str())
            .unwrap_or("erreur inconnue");
        if modele_absent(statut.as_u16(), detail) {
            return Err(Echec::ModeleAbsent(detail.to_string()));
        }
        return Err(Echec::Autre(match statut.as_u16() {
            401 | 403 => format!("Clé API refusée ({statut}) : vérifiez-la dans Réglages → Assistant IA"),
            429 => "Trop de demandes à l'IA pour le moment (limite gratuite atteinte) : réessayez dans une minute".to_string(),
            _ => format!("L'IA a répondu {statut} : {detail}"),
        }));
    }
    corps["choices"][0]["message"]["content"]
        .as_str()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| Echec::Autre("L'IA n'a rien répondu".to_string()))
}

/// Extrait l'objet JSON d'une réponse d'IA (avec ou sans bloc ```json).
pub fn extraire_json(texte: &str) -> Option<serde_json::Value> {
    let debut = texte.find('{')?;
    let fin = texte.rfind('}')?;
    if fin <= debut {
        return None;
    }
    serde_json::from_str(&texte[debut..=fin]).ok()
}

/// Demande des conseils à l'IA configurée.
/// Vérifie que l'IA répond vraiment (adresse, clé et modèle). Renvoie le modèle utilisé
/// (éventuellement remplacé) et la réponse.
pub async fn tester(base: &Base) -> Result<(String, String), String> {
    let cfg = config(base).await?;
    let rep = discuter(
        &cfg,
        vec![json!({ "role": "user", "content":
            "Réponds seulement, en français : « Scantock est bien connecté à l'IA. »" })],
        0.0,
        Duration::from_secs(45),
    )
    .await?;
    let modele = config(base).await.map(|c| c.modele).unwrap_or(cfg.modele);
    Ok((modele, rep))
}

pub async fn conseils(base: &Base, previsions: &[Prevision]) -> Result<String, String> {
    let cfg = config(base).await?;
    let situation = resume(previsions);
    if situation.is_empty() {
        return Ok("Rien d'inquiétant : aucun article ne risque de manquer bientôt. 👍".into());
    }
    discuter(
        &cfg,
        vec![
            json!({ "role": "system", "content":
              "Tu es l'assistant de gestion de stock de Scantock. À partir des statistiques fournies, \
               donne en français des conseils courts, concrets et classés par urgence : quoi racheter, \
               en quelle quantité approximative, et ce qui part vite. 6 puces maximum, pas d'introduction, \
               n'invente aucun chiffre qui ne figure pas dans les données." }),
            json!({ "role": "user", "content": format!("Situation actuelle du stock :\n{situation}") }),
        ],
        0.3,
        Duration::from_secs(60),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prevision(niveau: Niveau, a_racheter: f64) -> Prevision {
        Prevision {
            produit_id: 1,
            nom: "Vis".into(),
            unite: "pièce".into(),
            emplacement_nom: None,
            quantite: 4.0,
            seuil_min: 10.0,
            sorties: 60.0,
            par_jour: 2.0,
            jours_restants: Some(2.0),
            a_racheter,
            niveau,
        }
    }

    #[test]
    fn json_dans_une_reponse() {
        let v = extraire_json("Voici :\n```json\n{\"nom\": \"Vis\"}\n```").unwrap();
        assert_eq!(v["nom"], "Vis");
        assert!(extraire_json("rien").is_none());
    }

    #[test]
    fn le_resume_ne_contient_que_des_statistiques() {
        let t = resume(&[prevision(Niveau::Urgent, 56.0), prevision(Niveau::Ok, 0.0)]);
        assert_eq!(t.lines().count(), 1);
        assert!(t.contains("Vis") && t.contains("2 jours de stock"));
    }
}

#[cfg(test)]
mod tests_modeles {
    use super::*;

    #[test]
    fn choix_d_un_modele_de_remplacement() {
        let groq: Vec<String> = [
            "llama-3.1-8b-instant",
            "openai/gpt-oss-120b",
            "groq/compound-mini",
            "whisper-large-v3",
        ]
        .map(String::from)
        .to_vec();
        let u = "https://api.groq.com/openai/v1";
        assert_eq!(
            meilleur_modele(u, "groq/compound", &groq).as_deref(),
            Some("groq/compound-mini")
        );
        assert_eq!(
            meilleur_modele(u, "llama-3.3-70b-versatile", &groq).as_deref(),
            Some("openai/gpt-oss-120b")
        );
        assert_eq!(
            meilleur_modele(u, "llama-3.1-8b-instant", &groq).as_deref(),
            Some("llama-3.1-8b-instant")
        );
        let gemini: Vec<String> = ["gemini-3-flash", "gemini-3-pro"]
            .map(String::from)
            .to_vec();
        let g = "https://generativelanguage.googleapis.com/v1beta/openai";
        assert_eq!(
            meilleur_modele(g, "gemini-2.5-flash", &gemini).as_deref(),
            Some("gemini-3-flash")
        );
        assert!(modele_absent(
            404,
            "The model `groq/compound` does not exist or you do not have access to it."
        ));
        assert!(modele_absent(
            400,
            "The model `llama3-70b-8192` has been decommissioned"
        ));
        assert!(!modele_absent(401, "Invalid API Key"));
        assert!(!modele_de_discussion("whisper-large-v3"));
        assert!(modele_de_discussion("llama-3.3-70b-versatile"));
    }
}
