//! Alertes de stock bas envoyées sur les téléphones (ntfy) et/ou par e-mail.
//!
//! - **ntfy** (https://ntfy.sh, libre et open source) : l'utilisateur installe
//!   l'application ntfy sur son téléphone et s'abonne au « sujet » configuré ;
//!   la notification arrive instantanément, sans compte.
//! - **E-mail** : via un serveur SMTP (Gmail, OVH, serveur de l'entreprise...).
//!
//! La configuration est stockée dans les réglages (clés `alerte_*` et `smtp_*`).

use std::collections::BTreeMap;
use std::time::Duration;

use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use serde::Serialize;
use serde_json::json;

use scantock_core::modeles::Produit;
use scantock_core::Base;

/// Valeur affichée à la place du mot de passe SMTP.
pub const MASQUE: &str = "••••••••";

/// Résultat de l'envoi sur chaque canal.
#[derive(Debug, Default, Serialize)]
pub struct Rapport {
    /// `None` : canal non configuré ; `Some(Ok)` : envoyé ; `Some(Err)` : erreur.
    pub ntfy: Option<Result<(), String>>,
    pub email: Option<Result<(), String>>,
}

impl Rapport {
    /// Vrai si au moins un canal est configuré.
    pub fn configure(&self) -> bool {
        self.ntfy.is_some() || self.email.is_some()
    }
}

fn valeur<'a>(r: &'a BTreeMap<String, String>, cle: &str) -> Option<&'a str> {
    r.get(cle).map(|s| s.trim()).filter(|s| !s.is_empty())
}

/// Envoie une notification ntfy (publication JSON : accents et émojis acceptés).
async fn envoyer_ntfy(
    url: &str,
    jeton: Option<&str>,
    titre: &str,
    message: &str,
    urgent: bool,
) -> Result<(), String> {
    let url = url.trim_end_matches('/');
    let (serveur, sujet) = url
        .rsplit_once('/')
        .filter(|(s, t)| {
            s.starts_with("http") && !t.is_empty() && !s.ends_with(':') && !s.ends_with('/')
        })
        .ok_or_else(|| "Adresse ntfy invalide (ex : https://ntfy.sh/mon-sujet)".to_string())?;
    // Fournisseur cryptographique de rustls (déjà installé par le serveur ; utile en test).
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;
    let mut req = client.post(serveur).json(&json!({
        "topic": sujet,
        "title": titre,
        "message": message,
        "tags": ["package", if urgent { "rotating_light" } else { "warning" }],
        "priority": if urgent { 5 } else { 4 },
    }));
    if let Some(j) = jeton {
        req = req.bearer_auth(j);
    }
    let rep = req
        .send()
        .await
        .map_err(|e| format!("ntfy injoignable : {e}"))?;
    if rep.status().is_success() {
        Ok(())
    } else {
        Err(format!("ntfy a répondu {}", rep.status()))
    }
}

/// Envoie un e-mail à tous les destinataires configurés.
async fn envoyer_email(
    r: &BTreeMap<String, String>,
    destinataires: &str,
    titre: &str,
    message: &str,
) -> Result<(), String> {
    let hote = valeur(r, "smtp_hote").ok_or("Serveur SMTP non configuré")?;
    let securite = valeur(r, "smtp_securite").unwrap_or("starttls");
    let utilisateur = valeur(r, "smtp_utilisateur");
    let expediteur = valeur(r, "smtp_expediteur")
        .or(utilisateur)
        .ok_or("Adresse d'expédition manquante")?;

    let mut transport = match securite {
        "tls" => AsyncSmtpTransport::<Tokio1Executor>::relay(hote),
        "aucune" => Ok(AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(
            hote,
        )),
        _ => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(hote),
    }
    .map_err(|e| format!("SMTP : {e}"))?
    .timeout(Some(Duration::from_secs(20)));
    if let Some(p) = valeur(r, "smtp_port").and_then(|p| p.parse::<u16>().ok()) {
        transport = transport.port(p);
    }
    if let (Some(u), Some(m)) = (utilisateur, valeur(r, "smtp_mot_de_passe")) {
        transport = transport.credentials(Credentials::new(u.to_string(), m.to_string()));
    }
    let transport = transport.build();

    let mut courriel = Message::builder()
        .from(
            format!("Scantock <{expediteur}>")
                .parse()
                .map_err(|_| format!("Adresse d'expédition invalide : {expediteur}"))?,
        )
        .subject(titre);
    let mut n = 0;
    for d in destinataires
        .split([',', ';', '\n'])
        .map(str::trim)
        .filter(|d| !d.is_empty())
    {
        courriel = courriel.to(d.parse().map_err(|_| format!("Adresse invalide : {d}"))?);
        n += 1;
    }
    if n == 0 {
        return Err("Aucun destinataire".into());
    }
    let courriel = courriel
        .header(ContentType::TEXT_PLAIN)
        .body(format!(
            "{message}\n\n-- \nAlerte envoyée automatiquement par Scantock."
        ))
        .map_err(|e| e.to_string())?;
    transport
        .send(courriel)
        .await
        .map(|_| ())
        .map_err(|e| format!("Envoi de l'e-mail impossible : {e}"))
}

/// Envoie un message sur tous les canaux configurés.
pub async fn envoyer(base: &Base, titre: &str, message: &str, urgent: bool) -> Rapport {
    let r = match base.reglages().await {
        Ok(r) => r,
        Err(e) => {
            tracing::error!("alertes : lecture des réglages impossible : {e}");
            return Rapport::default();
        }
    };
    let mut rapport = Rapport::default();
    if let Some(url) = valeur(&r, "alerte_ntfy") {
        rapport.ntfy =
            Some(envoyer_ntfy(url, valeur(&r, "alerte_ntfy_jeton"), titre, message, urgent).await);
    }
    if let Some(dest) = valeur(&r, "alerte_emails") {
        rapport.email = Some(envoyer_email(&r, dest, titre, message).await);
    }
    for (canal, res) in [("ntfy", &rapport.ntfy), ("e-mail", &rapport.email)] {
        if let Some(Err(e)) = res {
            tracing::warn!("alerte {canal} non envoyée : {e}");
        }
    }
    rapport
}

/// Vrai si un mouvement vient de faire passer le produit sous son seuil.
pub fn franchit_seuil(p: &Produit, stock_avant: f64) -> bool {
    p.seuil_min > 0.0 && stock_avant > p.seuil_min && p.quantite <= p.seuil_min
}

/// Envoie l'alerte « stock bas » d'un produit (en tâche de fond).
pub fn alerter_stock_bas(base: Base, p: Produit) {
    tokio::spawn(async move {
        let rupture = p.quantite <= 0.0;
        let nombre = |v: f64| {
            let s = format!("{v:.3}");
            s.trim_end_matches('0')
                .trim_end_matches('.')
                .replace('.', ",")
        };
        let titre = if rupture {
            format!("Rupture de stock · {}", p.nom)
        } else {
            format!("Stock bas · {}", p.nom)
        };
        let mut message = if rupture {
            format!(
                "📦 Plus rien en stock (seuil : {} {})",
                nombre(p.seuil_min),
                p.unite
            )
        } else {
            format!(
                "📦 Plus que {} {} (seuil : {})",
                nombre(p.quantite),
                p.unite,
                nombre(p.seuil_min)
            )
        };
        if let Some(e) = &p.emplacement_nom {
            message.push_str(&format!("\n📍 {e}"));
        }
        message.push_str(&format!("\n🏷️ {}", p.code));
        envoyer(&base, &titre, &message, rupture).await;
    });
}
