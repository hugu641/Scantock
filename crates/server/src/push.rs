//! Notifications Web Push : alertes de stock affichées par le navigateur / l'application
//! installée (Chrome, Edge, Safari iOS 16.4+…), même quand Scantock est fermé.
//!
//! - Une paire de clés VAPID est créée au premier besoin et gardée en base
//!   (clés `push_vapid_*`, jamais renvoyées par l'API des réglages).
//! - Chaque appareil s'abonne depuis l'interface (`/push/abonnement`).
//! - Les alertes ne sont envoyées qu'aux personnes qui ont accès à l'emplacement de l'article.
//! - Un abonnement refusé par le service de push (404 / 410) est supprimé.

use std::time::Duration;

use base64ct::{Base64UrlUnpadded, Encoding as _};
use serde_json::json;
use web_push_native::jwt_simple::algorithms::{ECDSAP256KeyPairLike, ES256KeyPair};
use web_push_native::p256::PublicKey;
use web_push_native::{Auth, WebPushBuilder};

use scantock_core::abonnements::AbonnementPush;
use scantock_core::modeles::Produit;
use scantock_core::Base;

const CLE_PRIVEE: &str = "push_vapid_prive";
/// Contact transmis aux services de push (obligatoire, sans donnée personnelle).
const CONTACT: &str = "mailto:scantock@localhost.invalid";

/// Paire de clés VAPID du serveur (créée au premier appel).
async fn cles(base: &Base) -> Result<ES256KeyPair, String> {
    if let Some(prive) = base.reglage(CLE_PRIVEE).await.map_err(|e| e.to_string())? {
        if let Ok(octets) = Base64UrlUnpadded::decode_vec(prive.trim()) {
            if let Ok(paire) = ES256KeyPair::from_bytes(&octets) {
                return Ok(paire);
            }
        }
    }
    let paire = ES256KeyPair::generate();
    base.ecrire_reglage(
        CLE_PRIVEE,
        &Base64UrlUnpadded::encode_string(&paire.to_bytes()),
    )
    .await
    .map_err(|e| e.to_string())?;
    Ok(paire)
}

/// Clé publique (base64url, format attendu par `applicationServerKey`).
pub async fn cle_publique(base: &Base) -> Result<String, String> {
    let paire = cles(base).await?;
    let public = paire.key_pair().public_key().to_bytes_uncompressed();
    Ok(Base64UrlUnpadded::encode_string(&public))
}

/// Envoie un message à un abonnement. `Ok(false)` : abonnement expiré (à supprimer).
async fn envoyer_un(
    client: &reqwest::Client,
    paire: &ES256KeyPair,
    a: &AbonnementPush,
    charge: &[u8],
) -> Result<bool, String> {
    let cle = Base64UrlUnpadded::decode_vec(&a.p256dh).map_err(|e| e.to_string())?;
    let auth = Base64UrlUnpadded::decode_vec(&a.auth).map_err(|e| e.to_string())?;
    let auth =
        Auth::try_from(&*auth).map_err(|_| "secret d'authentification invalide".to_string())?;
    let requete = WebPushBuilder::new(
        a.endpoint
            .parse()
            .map_err(|_| "adresse invalide".to_string())?,
        PublicKey::from_sec1_bytes(&cle).map_err(|e| e.to_string())?,
        auth,
    )
    .with_vapid(paire, CONTACT)
    .build(charge.to_vec())
    .map_err(|e| e.to_string())?;
    let (parties, corps) = requete.into_parts();
    let reponse = client
        .post(parties.uri.to_string())
        .headers(parties.headers)
        .body(corps)
        .send()
        .await
        .map_err(|e| format!("service de push injoignable : {e}"))?;
    let statut = reponse.status();
    if statut.is_success() {
        Ok(true)
    } else if statut.as_u16() == 404 || statut.as_u16() == 410 {
        Ok(false)
    } else {
        Err(format!("le service de push a répondu {statut}"))
    }
}

/// Envoie une notification à ces abonnements ; renvoie le nombre d'envois réussis.
pub async fn envoyer_a(
    base: &Base,
    abonnements: &[AbonnementPush],
    contenu: serde_json::Value,
) -> usize {
    if abonnements.is_empty() {
        return 0;
    }
    let _ = rustls::crypto::ring::default_provider().install_default();
    let Ok(paire) = cles(base).await else {
        return 0;
    };
    let Ok(client) = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
    else {
        return 0;
    };
    let charge = contenu.to_string().into_bytes();
    let mut reussis = 0;
    for a in abonnements {
        match envoyer_un(&client, &paire, a, &charge).await {
            Ok(true) => reussis += 1,
            Ok(false) => {
                let _ = base.supprimer_abonnement_push(&a.endpoint).await;
            }
            Err(e) => tracing::warn!("notification push non envoyée : {e}"),
        }
    }
    reussis
}

/// Alerte de stock bas / rupture, envoyée aux appareils des personnes autorisées.
pub fn alerter(base: Base, p: Produit) {
    tokio::spawn(async move {
        let Ok(abonnements) = base.abonnements_push().await else {
            return;
        };
        if abonnements.is_empty() {
            return;
        }
        let Ok(utilisateurs) = base.utilisateurs().await else {
            return;
        };
        let autorises: Vec<AbonnementPush> = abonnements
            .into_iter()
            .filter(|a| {
                utilisateurs
                    .iter()
                    .find(|u| u.id == a.utilisateur_id)
                    .is_some_and(|u| u.peut_voir(p.emplacement_id))
            })
            .collect();
        let nombre = |v: f64| {
            let s = format!("{v:.3}");
            s.trim_end_matches('0')
                .trim_end_matches('.')
                .replace('.', ",")
        };
        let rupture = p.quantite <= 0.0;
        let titre = if rupture {
            format!("Rupture de stock · {}", p.nom)
        } else {
            format!("Stock bas · {}", p.nom)
        };
        let mut corps = if rupture {
            "Plus rien en stock".to_string()
        } else {
            format!(
                "Plus que {} {} (seuil {})",
                nombre(p.quantite),
                p.unite,
                nombre(p.seuil_min)
            )
        };
        if let Some(e) = &p.emplacement_nom {
            corps.push_str(&format!(" · {e}"));
        }
        envoyer_a(
            &base,
            &autorises,
            json!({ "titre": titre, "corps": corps, "url": format!("#/produit/{}", p.id), "tag": format!("stock-{}", p.id), "rupture": rupture }),
        )
        .await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    use axum::http::HeaderMap;
    use axum::routing::post;
    use web_push_native::p256::elliptic_curve::{sec1::ToSec1Point, Generate};
    use web_push_native::p256::SecretKey;

    #[tokio::test]
    async fn cle_publique_stable_et_au_bon_format() {
        let base = Base::en_memoire().await.unwrap();
        let a = cle_publique(&base).await.unwrap();
        let b = cle_publique(&base).await.unwrap();
        assert_eq!(a, b, "la clé doit être conservée entre deux appels");
        // Point non compressé P-256 : 65 octets → 87 caractères base64url.
        assert_eq!(Base64UrlUnpadded::decode_vec(&a).unwrap().len(), 65);
    }

    #[tokio::test]
    async fn envoi_chiffre_signe_vapid() {
        let recu: Arc<Mutex<Option<(HeaderMap, usize)>>> = Arc::new(Mutex::new(None));
        let copie = recu.clone();
        let app = axum::Router::new().route(
            "/push",
            post(move |en_tetes: HeaderMap, corps: axum::body::Bytes| {
                let copie = copie.clone();
                async move {
                    *copie.lock().unwrap() = Some((en_tetes, corps.len()));
                    axum::http::StatusCode::CREATED
                }
            }),
        );
        let ecoute = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let adresse = ecoute.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(ecoute, app).await.unwrap() });

        // Faux navigateur : sa clé publique et son secret d'authentification.
        let secret = SecretKey::generate();
        let public = secret.public_key().to_sec1_point(false);
        let abonnement = AbonnementPush {
            utilisateur_id: 1,
            endpoint: format!("http://{adresse}/push"),
            p256dh: Base64UrlUnpadded::encode_string(public.as_bytes()),
            auth: Base64UrlUnpadded::encode_string(&[7u8; 16]),
        };
        let base = Base::en_memoire().await.unwrap();
        let ok = envoyer_a(&base, &[abonnement], json!({ "titre": "t", "corps": "c" })).await;
        assert_eq!(ok, 1);
        let (en_tetes, taille) = recu.lock().unwrap().take().expect("requête reçue");
        assert_eq!(en_tetes["content-encoding"], "aes128gcm");
        assert!(en_tetes["authorization"]
            .to_str()
            .unwrap()
            .starts_with("vapid"));
        assert!(taille > 50, "le corps doit être chiffré");
    }
}
