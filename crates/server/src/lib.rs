//! # scantock-server
//!
//! Serveur Scantock : API REST `/api/v1`, WebSocket temps réel, interface web
//! intégrée, HTTP + HTTPS (certificat auto-signé) et annonce mDNS.
//!
//! La bibliothèque est utilisée par le binaire `scantock-server` et par
//! l'application Tauri en « mode serveur ».

pub mod alertes;
pub mod api;
pub mod auth;
pub mod codes;
pub mod erreur;
pub mod etat;
pub mod fiche;
pub mod ia;
pub mod import_assistant;
pub mod livraison;
pub mod maj;
pub mod push;
pub mod recherche;
pub mod reseau;
pub mod sauvegardes;
pub mod statique;
pub mod tls;
pub mod web;
pub mod ws;

use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener};
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::extract::DefaultBodyLimit;
use axum::http::{header, HeaderName, HeaderValue, Method};
use axum::routing::get;
use axum::Router;
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::TraceLayer;

use scantock_core::Base;

pub use etat::{AdresseConnexion, Etat, Evenement, InfoConnexion};

/// Taille maximale d'une requête (restauration de sauvegarde, import CSV).
const TAILLE_MAX_REQUETE: usize = 512 * 1024 * 1024;

/// Politique de sécurité du contenu de l'interface web.
const CSP: &str = "default-src 'self'; img-src 'self' data: blob:; media-src 'self' blob:; \
    style-src 'self' 'unsafe-inline'; script-src 'self' 'wasm-unsafe-eval'; \
    connect-src 'self' ws: wss:; worker-src 'self' blob:; frame-ancestors 'none'; base-uri 'self'";

/// Configuration du serveur.
#[derive(Debug, Clone)]
pub struct Config {
    /// Dossier des données (base SQLite, photos, certificats).
    pub dossier_donnees: PathBuf,
    /// Adresse d'écoute (0.0.0.0 = toutes les interfaces).
    pub adresse: IpAddr,
    /// Port HTTP.
    pub port_http: u16,
    /// Port HTTPS (`None` pour désactiver HTTPS).
    pub port_https: Option<u16>,
    /// Certificat TLS fourni (sinon auto-signé).
    pub tls_cert: Option<PathBuf>,
    /// Clé privée TLS fournie.
    pub tls_cle: Option<PathBuf>,
    /// Annonce mDNS sur le réseau local.
    pub mdns: bool,
    /// URL(s) publiques à annoncer à la place des adresses détectées (Docker, proxy...).
    pub urls_publiques: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            dossier_donnees: PathBuf::from("data"),
            adresse: IpAddr::V4(Ipv4Addr::UNSPECIFIED),
            port_http: 8080,
            port_https: Some(8443),
            tls_cert: None,
            tls_cle: None,
            mdns: true,
            urls_publiques: Vec::new(),
        }
    }
}

/// Contenu du QR de connexion : l'URL, suivie de l'empreinte du certificat en fragment.
///
/// Un appareil photo ordinaire ouvre simplement l'URL dans le navigateur ;
/// l'application Scantock lit en plus l'empreinte pour épingler le certificat.
pub fn contenu_qr(url: &str, empreinte: Option<&str>) -> String {
    match empreinte {
        Some(e) if url.starts_with("https://") => format!("{url}/#scantock-fp={e}"),
        _ => format!("{url}/"),
    }
}

/// URLs des adresses du réseau local détectées (HTTPS puis HTTP), d'après la
/// configuration d'écoute. Toujours calculées, indépendamment des URLs publiques.
fn urls_locales(config: &Config) -> Vec<String> {
    let ips: Vec<String> = match config.adresse {
        IpAddr::V4(ip) if ip.is_unspecified() => reseau::adresses_locales()
            .into_iter()
            .map(|ip| ip.to_string())
            .collect(),
        IpAddr::V6(ip) if ip.is_unspecified() => reseau::adresses_locales()
            .into_iter()
            .map(|ip| ip.to_string())
            .collect(),
        ip => vec![ip.to_string()],
    };
    let ips = if ips.is_empty() {
        vec!["127.0.0.1".to_string()]
    } else {
        ips
    };
    let mut urls = Vec::new();
    for ip in &ips {
        if let Some(p) = config.port_https {
            urls.push(format!("https://{ip}:{p}"));
        }
    }
    for ip in &ips {
        urls.push(format!("http://{ip}:{}", config.port_http));
    }
    urls
}

/// Construit les informations de connexion affichées aux utilisateurs.
pub fn info_connexion(config: &Config, empreinte: Option<String>) -> InfoConnexion {
    let locales = urls_locales(config);
    // Adresses annoncées (QR) : publiques si configurées, sinon les locales.
    let mut urls: Vec<String> = config
        .urls_publiques
        .iter()
        .map(|u| u.trim().trim_end_matches('/').to_string())
        .filter(|u| !u.is_empty())
        .collect();
    if urls.is_empty() {
        urls = locales.clone();
    }
    InfoConnexion {
        adresses: urls
            .iter()
            .map(|u| AdresseConnexion {
                url: u.clone(),
                qr: contenu_qr(u, empreinte.as_deref()),
            })
            .collect(),
        adresses_locales: locales,
        empreinte,
        port_http: config.port_http,
        port_https: config.port_https,
        hote: reseau::nom_hote(),
    }
}

/// Construit le routeur complet (API + WebSocket + interface web).
pub fn routeur(etat: Etat) -> Router {
    // CORS : seule l'application Tauri (origine différente) en a besoin.
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list([
            HeaderValue::from_static("tauri://localhost"),
            HeaderValue::from_static("http://tauri.localhost"),
            HeaderValue::from_static("https://tauri.localhost"),
        ]))
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE])
        .expose_headers([header::CONTENT_DISPOSITION]);

    let api = api::routes().route("/ws", get(ws::ws));
    Router::new()
        .nest("/api/v1", api)
        .fallback(statique::servir)
        .layer(DefaultBodyLimit::max(TAILLE_MAX_REQUETE))
        .layer(cors)
        .layer(SetResponseHeaderLayer::if_not_present(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static(CSP),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("permissions-policy"),
            HeaderValue::from_static("camera=(self)"),
        ))
        .layer(TraceLayer::new_for_http())
        .with_state(etat)
}

/// Serveur en cours d'exécution.
pub struct Serveur {
    /// Informations de connexion (adresses, empreinte du certificat).
    pub info: InfoConnexion,
    /// État partagé (accès direct à la base pour l'application hôte).
    pub etat: Etat,
    poignee: axum_server::Handle<SocketAddr>,
    taches: Vec<tokio::task::JoinHandle<()>>,
    purge: tokio::task::JoinHandle<()>,
    mdns: Option<mdns_sd::ServiceDaemon>,
}

impl Serveur {
    /// Arrête proprement le serveur (5 s maximum pour terminer les requêtes en cours).
    pub async fn arreter(self) {
        self.poignee.graceful_shutdown(Some(Duration::from_secs(5)));
        self.purge.abort();
        if let Some(m) = &self.mdns {
            let _ = m.shutdown();
        }
        for t in self.taches {
            let _ = tokio::time::timeout(Duration::from_secs(6), t).await;
        }
        self.etat.base.fermer().await;
    }
}

/// Ouvre un port TCP, avec un message clair s'il est déjà utilisé.
fn ouvrir_port(adresse: IpAddr, port: u16) -> Result<TcpListener> {
    let addr = SocketAddr::new(adresse, port);
    let l = TcpListener::bind(addr).with_context(|| {
        format!("impossible d'écouter sur {addr} (port déjà utilisé ou droits insuffisants)")
    })?;
    l.set_nonblocking(true)?;
    Ok(l)
}

/// Installe le fournisseur cryptographique de rustls (une seule fois par processus).
fn installer_crypto() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// Démarre le serveur et rend la main immédiatement (les écoutes tournent en tâche de fond).
pub async fn demarrer(config: Config) -> Result<Serveur> {
    installer_crypto();
    std::fs::create_dir_all(&config.dossier_donnees).with_context(|| {
        format!(
            "création du dossier de données {}",
            config.dossier_donnees.display()
        )
    })?;
    let base = Base::ouvrir(&config.dossier_donnees.join("scantock.db"))
        .await
        .context("ouverture de la base de données")?;

    // Certificat HTTPS.
    let tls = match config.port_https {
        Some(_) => {
            let mut noms: Vec<String> = reseau::adresses_locales()
                .iter()
                .map(|ip| ip.to_string())
                .collect();
            let hote = reseau::nom_hote();
            noms.push(format!("{hote}.local"));
            noms.push(hote);
            Some(tls::charger_ou_generer(
                &config.dossier_donnees,
                config.tls_cert.as_deref(),
                config.tls_cle.as_deref(),
                &noms,
            )?)
        }
        None => None,
    };
    let empreinte = tls.as_ref().map(|t| t.empreinte.clone());
    let info = info_connexion(&config, empreinte.clone());
    let etat = Etat::nouveau(base, config.dossier_donnees.clone(), info.clone());
    if let Err(e) = etat.recharger_postes().await {
        tracing::warn!("postes de scan non chargés : {e}");
    }
    let app = routeur(etat.clone());

    let poignee = axum_server::Handle::new();
    let mut taches = Vec::new();

    // HTTP
    let ecoute_http = ouvrir_port(config.adresse, config.port_http)?;
    let serveur_http = axum_server::from_tcp(ecoute_http)?.handle(poignee.clone());
    let app_http = app.clone();
    taches.push(tokio::spawn(async move {
        if let Err(e) = serveur_http.serve(app_http.into_make_service()).await {
            tracing::error!("serveur HTTP arrêté : {e}");
        }
    }));

    // HTTPS
    if let (Some(port), Some(tls)) = (config.port_https, &tls) {
        let conf = axum_server::tls_rustls::RustlsConfig::from_pem(
            tls.cert_pem.clone(),
            tls.cle_pem.clone(),
        )
        .await
        .context("configuration TLS (certificat ou clé invalide)")?;
        let ecoute_https = ouvrir_port(config.adresse, port)?;
        let serveur_https =
            axum_server::tls_rustls::from_tcp_rustls(ecoute_https, conf)?.handle(poignee.clone());
        taches.push(tokio::spawn(async move {
            if let Err(e) = serveur_https.serve(app.into_make_service()).await {
                tracing::error!("serveur HTTPS arrêté : {e}");
            }
        }));
    }

    // Purge périodique des sessions expirées.
    // (tâche interrompue par `Serveur::arreter`).
    let base_purge = etat.base.clone();
    let donnees_purge = etat.dossier_donnees.clone();
    let purge = tokio::spawn(async move {
        let mut intervalle = tokio::time::interval(Duration::from_secs(3600));
        loop {
            intervalle.tick().await;
            let _ = base_purge.purger_sessions().await;
            // Sauvegarde quotidienne (jours ouvrés), vérifiée toutes les heures.
            sauvegardes::sauvegarde_du_jour(&base_purge, &donnees_purge).await;
        }
    });

    let mdns = if config.mdns {
        reseau::annoncer(config.port_http, config.port_https, empreinte.as_deref())
    } else {
        None
    };

    Ok(Serveur {
        info,
        etat,
        poignee,
        taches,
        purge,
        mdns,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Avec une URL publique configurée, elle est bien annoncée (QR), mais les
    /// adresses locales restent fournies : l'application peut donc se connecter
    /// à la maison (adresse locale) comme à distance (adresse publique).
    #[test]
    fn url_publique_sans_perdre_les_adresses_locales() {
        let config = Config {
            adresse: IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)),
            port_http: 8080,
            port_https: Some(8443),
            urls_publiques: vec!["https://scantock.example.com:8443".to_string()],
            ..Default::default()
        };
        let info = info_connexion(&config, Some("ab".repeat(32)));
        // Adresse annoncée = la publique.
        assert_eq!(info.adresses[0].url, "https://scantock.example.com:8443");
        // Les adresses locales restent disponibles pour la connexion automatique.
        assert!(info
            .adresses_locales
            .contains(&"https://127.0.0.1:8443".to_string()));
        assert!(info
            .adresses_locales
            .contains(&"http://127.0.0.1:8080".to_string()));
    }
}
