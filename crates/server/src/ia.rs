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
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::Client::builder()
        .timeout(delai)
        .build()
        .map_err(|e| e.to_string())?;
    let adresse = format!("{}/chat/completions", cfg.url.trim_end_matches('/'));
    let mut req = client.post(adresse).json(&json!({
        "model": cfg.modele,
        "temperature": temperature,
        "messages": messages,
    }));
    if let Some(c) = &cfg.cle {
        req = req.bearer_auth(c);
    }
    let rep = req.send().await.map_err(|e| {
        if e.is_timeout() {
            "L'IA a mis trop de temps à répondre".to_string()
        } else {
            format!("IA injoignable : {e}")
        }
    })?;
    let statut = rep.status();
    let corps: serde_json::Value = rep
        .json()
        .await
        .map_err(|e| format!("Réponse de l'IA illisible : {e}"))?;
    if !statut.is_success() {
        let detail = corps["error"]["message"]
            .as_str()
            .or_else(|| corps[0]["error"]["message"].as_str())
            .unwrap_or("erreur inconnue");
        return Err(format!("L'IA a répondu {statut} : {detail}"));
    }
    corps["choices"][0]["message"]["content"]
        .as_str()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "L'IA n'a rien répondu".to_string())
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
