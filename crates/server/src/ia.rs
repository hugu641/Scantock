//! Assistant IA facultatif : résume les prévisions de consommation en conseils
//! (« pensez à racheter… ») via n'importe quel service compatible OpenAI
//! (Google Gemini, Groq, OpenRouter, Ollama sur votre PC…), avec VOTRE clé.
//!
//! Rien n'est envoyé tant que l'administrateur n'a pas renseigné l'adresse, le
//! modèle et la clé dans les réglages. Seules des **statistiques** sont transmises
//! (nom de l'article, stock, seuil, consommation moyenne) : jamais de photos,
//! d'utilisateurs, de prix ni d'historique détaillé.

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

/// Demande des conseils à l'IA configurée.
pub async fn conseils(base: &Base, previsions: &[Prevision]) -> Result<String, String> {
    let r = base.reglages().await.map_err(|e| e.to_string())?;
    let lire = |cle: &str| {
        r.get(cle)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    };
    let (Some(url), Some(modele)) = (lire("ia_url"), lire("ia_modele")) else {
        return Err("L'assistant IA n'est pas configuré (Réglages → Assistant IA)".into());
    };
    let cle = lire("ia_cle");
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Adresse de l'IA invalide".into());
    }
    let situation = resume(previsions);
    if situation.is_empty() {
        return Ok("Rien d'inquiétant : aucun article ne risque de manquer bientôt. 👍".into());
    }
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?;
    let adresse = format!("{}/chat/completions", url.trim_end_matches('/'));
    let mut req = client.post(adresse).json(&json!({
        "model": modele,
        "temperature": 0.3,
        "messages": [
            { "role": "system", "content":
              "Tu es l'assistant de gestion de stock de Scantock. À partir des statistiques fournies, \
               donne en français des conseils courts, concrets et classés par urgence : quoi racheter, \
               en quelle quantité approximative, et ce qui part vite. 6 puces maximum, pas d'introduction, \
               n'invente aucun chiffre qui ne figure pas dans les données." },
            { "role": "user", "content": format!("Situation actuelle du stock :\n{situation}") }
        ],
    }));
    if let Some(c) = cle {
        req = req.bearer_auth(c);
    }
    let rep = req
        .send()
        .await
        .map_err(|e| format!("IA injoignable : {e}"))?;
    let statut = rep.status();
    let corps: serde_json::Value = rep
        .json()
        .await
        .map_err(|e| format!("Réponse de l'IA illisible : {e}"))?;
    if !statut.is_success() {
        let detail = corps["error"]["message"]
            .as_str()
            .unwrap_or("erreur inconnue");
        return Err(format!("L'IA a répondu {statut} : {detail}"));
    }
    corps["choices"][0]["message"]["content"]
        .as_str()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "L'IA n'a rien répondu".to_string())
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
    fn le_resume_ne_contient_que_des_statistiques() {
        let t = resume(&[prevision(Niveau::Urgent, 56.0), prevision(Niveau::Ok, 0.0)]);
        assert_eq!(t.lines().count(), 1);
        assert!(t.contains("Vis") && t.contains("2 jours de stock"));
    }
}
