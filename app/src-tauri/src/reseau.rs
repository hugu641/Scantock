//! Accès réseau natif de l'application : requêtes HTTP et WebSocket vers le serveur
//! Scantock, avec épinglage du certificat HTTPS (empreinte SHA-256).
//!
//! Le serveur utilise par défaut un certificat auto-signé : au lieu de le refuser,
//! on vérifie que son empreinte est exactement celle lue dans le QR de connexion.

use std::sync::{Arc, Mutex};

use anyhow::{anyhow, bail, Context, Result};
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::{Method, Request, Uri};
use hyper_util::rt::TokioIo;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{verify_tls12_signature, verify_tls13_signature, CryptoProvider};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, SignatureScheme};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

/// Délai maximal d'établissement de connexion.
const DELAI_CONNEXION: std::time::Duration = std::time::Duration::from_secs(8);
/// Délai maximal d'une requête complète (envoi de sauvegarde compris).
const DELAI_REQUETE: std::time::Duration = std::time::Duration::from_secs(300);

fn fournisseur() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// Vérificateur qui accepte uniquement le certificat dont l'empreinte est épinglée.
/// Si aucune empreinte n'est fournie, il accepte tout et mémorise l'empreinte vue
/// (utilisé pour « sonder » un serveur avant de demander confirmation à l'utilisateur).
#[derive(Debug)]
struct Epinglage {
    attendue: Option<String>,
    vue: Mutex<Option<String>>,
    fournisseur: Arc<CryptoProvider>,
}

impl ServerCertVerifier for Epinglage {
    fn verify_server_cert(
        &self,
        certificat: &CertificateDer<'_>,
        _intermediaires: &[CertificateDer<'_>],
        _nom: &ServerName<'_>,
        _ocsp: &[u8],
        _maintenant: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let empreinte = hex::encode(Sha256::digest(certificat.as_ref()));
        if let Ok(mut v) = self.vue.lock() {
            *v = Some(empreinte.clone());
        }
        match &self.attendue {
            Some(a) if a.eq_ignore_ascii_case(&empreinte) => Ok(ServerCertVerified::assertion()),
            Some(_) => Err(rustls::Error::General(
                "l'empreinte du certificat ne correspond pas au serveur enregistré".into(),
            )),
            None => Ok(ServerCertVerified::assertion()),
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(
            message,
            cert,
            dss,
            &self.fournisseur.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(
            message,
            cert,
            dss,
            &self.fournisseur.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.fournisseur
            .signature_verification_algorithms
            .supported_schemes()
    }
}

/// Flux réseau : TCP simple ou TLS.
pub enum Flux {
    Tcp(TcpStream),
    Tls(Box<tokio_rustls::client::TlsStream<TcpStream>>),
}

impl AsyncRead for Flux {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.get_mut() {
            Flux::Tcp(s) => std::pin::Pin::new(s).poll_read(cx, buf),
            Flux::Tls(s) => std::pin::Pin::new(s.as_mut()).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Flux {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        match self.get_mut() {
            Flux::Tcp(s) => std::pin::Pin::new(s).poll_write(cx, buf),
            Flux::Tls(s) => std::pin::Pin::new(s.as_mut()).poll_write(cx, buf),
        }
    }

    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.get_mut() {
            Flux::Tcp(s) => std::pin::Pin::new(s).poll_flush(cx),
            Flux::Tls(s) => std::pin::Pin::new(s.as_mut()).poll_flush(cx),
        }
    }

    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match self.get_mut() {
            Flux::Tcp(s) => std::pin::Pin::new(s).poll_shutdown(cx),
            Flux::Tls(s) => std::pin::Pin::new(s.as_mut()).poll_shutdown(cx),
        }
    }
}

/// Ouvre une connexion vers l'hôte de l'URI (`http`, `https`, `ws`, `wss`).
///
/// Renvoie le flux et l'empreinte du certificat présenté (HTTPS uniquement).
pub async fn connecter(uri: &Uri, empreinte: Option<&str>) -> Result<(Flux, Option<String>)> {
    let hote = uri.host().ok_or_else(|| anyhow!("adresse sans hôte"))?;
    let hote = hote
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    let securise = matches!(uri.scheme_str(), Some("https") | Some("wss"));
    let port = uri.port_u16().unwrap_or(if securise { 443 } else { 80 });
    let tcp = tokio::time::timeout(DELAI_CONNEXION, TcpStream::connect((hote.as_str(), port)))
        .await
        .map_err(|_| anyhow!("délai de connexion dépassé ({hote}:{port})"))?
        .with_context(|| format!("connexion impossible à {hote}:{port}"))?;
    let _ = tcp.set_nodelay(true);
    if !securise {
        return Ok((Flux::Tcp(tcp), None));
    }
    let verificateur = Arc::new(Epinglage {
        attendue: empreinte.map(str::to_string),
        vue: Mutex::new(None),
        fournisseur: fournisseur(),
    });
    let config = ClientConfig::builder_with_provider(fournisseur())
        .with_safe_default_protocol_versions()
        .map_err(|e| anyhow!("configuration TLS : {e}"))?
        .dangerous()
        .with_custom_certificate_verifier(verificateur.clone())
        .with_no_client_auth();
    let nom = ServerName::try_from(hote.clone()).map_err(|_| anyhow!("nom d'hôte invalide"))?;
    let tls = tokio::time::timeout(
        DELAI_CONNEXION,
        TlsConnector::from(Arc::new(config)).connect(nom, tcp),
    )
    .await
    .map_err(|_| anyhow!("délai de connexion TLS dépassé"))?
    .map_err(|e| anyhow!("connexion sécurisée refusée : {e}"))?;
    let vue = verificateur.vue.lock().ok().and_then(|v| v.clone());
    Ok((Flux::Tls(Box::new(tls)), vue))
}

/// Réponse HTTP brute.
pub struct Reponse {
    pub statut: u16,
    pub type_contenu: String,
    pub corps: Bytes,
}

/// Envoie une requête HTTP/1.1 et lit toute la réponse.
pub async fn requete(
    methode: &str,
    url: &str,
    entetes: &[(String, String)],
    corps: Vec<u8>,
    empreinte: Option<&str>,
) -> Result<Reponse> {
    let uri: Uri = url.parse().context("adresse invalide")?;
    let (flux, _) = connecter(&uri, empreinte).await?;
    let (mut envoi, connexion) = hyper::client::conn::http1::handshake(TokioIo::new(flux))
        .await
        .context("échange HTTP impossible")?;
    tokio::spawn(async move {
        let _ = connexion.await;
    });
    let autorite = uri
        .authority()
        .map(|a| a.as_str().to_string())
        .unwrap_or_default();
    let chemin = uri
        .path_and_query()
        .map(|p| p.as_str().to_string())
        .unwrap_or_else(|| "/".into());
    let mut req = Request::builder()
        .method(Method::from_bytes(methode.as_bytes()).context("méthode HTTP invalide")?)
        .uri(chemin)
        .header(hyper::header::HOST, autorite);
    for (k, v) in entetes {
        req = req.header(k.as_str(), v.as_str());
    }
    let req = req.body(Full::new(Bytes::from(corps)))?;
    let rep = tokio::time::timeout(DELAI_REQUETE, envoi.send_request(req))
        .await
        .map_err(|_| anyhow!("délai de réponse dépassé"))??;
    let statut = rep.status().as_u16();
    let type_contenu = rep
        .headers()
        .get(hyper::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let corps = tokio::time::timeout(DELAI_REQUETE, rep.into_body().collect())
        .await
        .map_err(|_| anyhow!("délai de réponse dépassé"))??
        .to_bytes();
    Ok(Reponse {
        statut,
        type_contenu,
        corps,
    })
}

/// Récupère l'empreinte du certificat d'un serveur HTTPS sans la vérifier.
pub async fn sonder(url: &str) -> Result<Option<String>> {
    let uri: Uri = url.parse().context("adresse invalide")?;
    if !matches!(uri.scheme_str(), Some("https")) {
        return Ok(None);
    }
    let (_, empreinte) = connecter(&uri, None).await?;
    if empreinte.is_none() {
        bail!("certificat introuvable");
    }
    Ok(empreinte)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Démarre un vrai serveur Scantock et vérifie l'épinglage du certificat.
    #[tokio::test]
    async fn requetes_http_et_https_epinglees() {
        let dossier =
            std::env::temp_dir().join(format!("scantock-app-test-{}", std::process::id()));
        let serveur = scantock_server::demarrer(scantock_server::Config {
            dossier_donnees: dossier.clone(),
            adresse: std::net::IpAddr::from([127, 0, 0, 1]),
            port_http: 18_080,
            port_https: Some(18_443),
            mdns: false,
            ..Default::default()
        })
        .await
        .expect("démarrage du serveur");
        let empreinte = serveur.info.empreinte.clone().expect("empreinte");

        // HTTP simple.
        let r = requete(
            "GET",
            "http://127.0.0.1:18080/api/v1/statut",
            &[],
            Vec::new(),
            None,
        )
        .await
        .expect("requête HTTP");
        assert_eq!(r.statut, 200);
        assert!(String::from_utf8_lossy(&r.corps).contains("Scantock"));

        // Sonde : récupère l'empreinte présentée.
        let vue = sonder("https://127.0.0.1:18443").await.expect("sonde");
        assert_eq!(vue.as_deref(), Some(empreinte.as_str()));

        // HTTPS avec la bonne empreinte.
        let r = requete(
            "GET",
            "https://127.0.0.1:18443/api/v1/statut",
            &[],
            Vec::new(),
            Some(&empreinte),
        )
        .await
        .expect("requête HTTPS épinglée");
        assert_eq!(r.statut, 200);

        // HTTPS avec une mauvaise empreinte : refusé.
        let faux = "00".repeat(32);
        assert!(requete(
            "GET",
            "https://127.0.0.1:18443/api/v1/statut",
            &[],
            Vec::new(),
            Some(&faux),
        )
        .await
        .is_err());

        // Envoi d'un corps JSON (création de l'administrateur).
        let r = requete(
            "POST",
            "https://127.0.0.1:18443/api/v1/installation",
            &[("Content-Type".into(), "application/json".into())],
            br#"{"nom":"Admin","pin":"1234"}"#.to_vec(),
            Some(&empreinte),
        )
        .await
        .expect("installation");
        assert_eq!(r.statut, 201);

        serveur.arreter().await;
        let _ = std::fs::remove_dir_all(&dossier);
    }
}
