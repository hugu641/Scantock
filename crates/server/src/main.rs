//! Binaire `scantock-server` : serveur Scantock autonome (headless).

use std::net::IpAddr;
use std::path::PathBuf;

use anyhow::Result;
use clap::builder::FalseyValueParser;
use clap::Parser;
use qrcode::render::unicode;
use qrcode::QrCode;
use tracing_subscriber::EnvFilter;

use scantock_server::{demarrer, tls, Config};

/// Serveur Scantock : gestion de stock par code-barres / QR code.
#[derive(Debug, Parser)]
#[command(name = "scantock-server", version, about)]
struct Arguments {
    /// Dossier des données (base SQLite, photos, certificats).
    #[arg(long, env = "SCANTOCK_DATA_DIR", default_value = "data")]
    data_dir: PathBuf,

    /// Adresse d'écoute.
    #[arg(long, env = "SCANTOCK_BIND", default_value = "0.0.0.0")]
    bind: IpAddr,

    /// Port HTTP.
    #[arg(long, env = "SCANTOCK_HTTP_PORT", default_value_t = 8080)]
    http_port: u16,

    /// Port HTTPS.
    #[arg(long, env = "SCANTOCK_HTTPS_PORT", default_value_t = 8443)]
    https_port: u16,

    /// Désactive HTTPS (la caméra ne fonctionnera pas dans les navigateurs mobiles).
    #[arg(long, env = "SCANTOCK_NO_HTTPS", value_parser = FalseyValueParser::new())]
    no_https: bool,

    /// Certificat TLS (PEM) à utiliser à la place du certificat auto-signé.
    #[arg(long, env = "SCANTOCK_TLS_CERT", requires = "tls_key")]
    tls_cert: Option<PathBuf>,

    /// Clé privée TLS (PEM).
    #[arg(long, env = "SCANTOCK_TLS_KEY", requires = "tls_cert")]
    tls_key: Option<PathBuf>,

    /// Désactive l'annonce mDNS sur le réseau local.
    #[arg(long, env = "SCANTOCK_NO_MDNS", value_parser = FalseyValueParser::new())]
    no_mdns: bool,

    /// URL(s) publiques à afficher dans le QR de connexion (séparées par des virgules),
    /// utile derrière Docker ou un proxy. Ex : https://192.168.1.10:8443
    #[arg(long, env = "SCANTOCK_URL_PUBLIQUE", value_delimiter = ',')]
    url_publique: Vec<String>,
}

fn main() -> Result<()> {
    // Une variable SCANTOCK_* vide (ex. Docker Compose sans valeur dans .env)
    // est ignorée, comme si elle n'était pas définie. Fait avant de démarrer le
    // moteur asynchrone : aucun autre thread n'existe encore.
    let vides: Vec<String> = std::env::vars_os()
        .filter_map(|(k, v)| {
            let k = k.into_string().ok()?;
            (k.starts_with("SCANTOCK_") && v.to_string_lossy().trim().is_empty()).then_some(k)
        })
        .collect();
    for k in vides {
        std::env::remove_var(k);
    }
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(lancer())
}

async fn lancer() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| EnvFilter::new("info,tower_http=warn,mdns_sd=warn")),
        )
        .init();

    let args = Arguments::parse();
    let config = Config {
        dossier_donnees: args.data_dir,
        adresse: args.bind,
        port_http: args.http_port,
        port_https: (!args.no_https).then_some(args.https_port),
        tls_cert: args.tls_cert,
        tls_cle: args.tls_key,
        mdns: !args.no_mdns,
        urls_publiques: args.url_publique,
    };
    let serveur = demarrer(config).await?;

    println!();
    println!("  📦 Scantock {} est démarré", env!("CARGO_PKG_VERSION"));
    println!();
    for a in &serveur.info.adresses {
        println!("     {}", a.url);
    }
    if let Some(e) = &serveur.info.empreinte {
        println!();
        println!("  Empreinte du certificat HTTPS (SHA-256) :");
        println!("     {}", tls::empreinte_lisible(e));
    }
    // QR de connexion directement dans le terminal.
    if let Some(a) = serveur.info.adresses.first() {
        if let Ok(code) = QrCode::new(a.qr.as_bytes()) {
            let rendu = code
                .render::<unicode::Dense1x2>()
                .dark_color(unicode::Dense1x2::Light)
                .light_color(unicode::Dense1x2::Dark)
                .build();
            println!();
            println!("  Scannez ce QR code pour connecter un appareil :");
            println!("{rendu}");
        }
    }
    println!("  Ctrl+C pour arrêter.");
    println!();

    attendre_arret().await;
    tracing::info!("arrêt en cours…");
    serveur.arreter().await;
    Ok(())
}

/// Attend Ctrl+C (ou SIGTERM sous Unix, envoyé par Docker).
async fn attendre_arret() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminer = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminer = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminer => {},
    }
}
