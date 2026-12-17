//! Application Scantock (Tauri 2) pour Windows, Linux et Android.
//!
//! Deux modes, choisis au premier lancement :
//! - **serveur** : l'application lance le serveur Scantock intégré (base locale,
//!   API, interface web pour les autres appareils du réseau) ;
//! - **client** : l'application se connecte à un serveur existant.
//!
//! Toutes les requêtes de l'interface vers le serveur passent par les commandes
//! ci-dessous (et non par le navigateur intégré), ce qui permet d'épingler le
//! certificat HTTPS auto-signé du serveur.

mod reseau;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::{mpsc, Mutex};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;

use scantock_server::{InfoConnexion, Serveur};

/// Erreur renvoyée à l'interface (texte en français).
type Resultat<T> = Result<T, String>;

fn texte_erreur(e: impl std::fmt::Display) -> String {
    e.to_string()
}

// ------------------------------------------------------------ Configuration

/// Configuration persistante de l'application.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ConfigApp {
    /// `serveur`, `client` ou `null` (premier lancement).
    pub mode: Option<String>,
    /// URL du serveur (mode client) : adresse principale / dernière qui a répondu.
    pub url: Option<String>,
    /// Adresses candidates du serveur (locale, publique…). L'application essaie
    /// chacune et utilise celle qui répond (connexion automatique maison/distance).
    #[serde(default)]
    pub urls: Vec<String>,
    /// Empreinte SHA-256 du certificat épinglé.
    pub empreinte: Option<String>,
}

fn chemin_config(app: &AppHandle) -> Resultat<PathBuf> {
    let dossier = app.path().app_config_dir().map_err(texte_erreur)?;
    std::fs::create_dir_all(&dossier).map_err(texte_erreur)?;
    Ok(dossier.join("config.json"))
}

#[tauri::command]
fn lire_config(app: AppHandle) -> Resultat<ConfigApp> {
    let chemin = chemin_config(&app)?;
    match std::fs::read_to_string(&chemin) {
        Ok(texte) => Ok(serde_json::from_str(&texte).unwrap_or_default()),
        Err(_) => Ok(ConfigApp::default()),
    }
}

#[tauri::command]
fn ecrire_config(app: AppHandle, config: ConfigApp) -> Resultat<()> {
    if let Some(m) = &config.mode {
        if m != "serveur" && m != "client" {
            return Err("Mode inconnu".into());
        }
    }
    let texte = serde_json::to_string_pretty(&config).map_err(texte_erreur)?;
    std::fs::write(chemin_config(&app)?, texte).map_err(texte_erreur)
}

// ------------------------------------------------------------ État partagé

/// Connexion WebSocket native en cours.
struct ConnexionWs {
    envoi: mpsc::UnboundedSender<Message>,
    tache: tokio::task::JoinHandle<()>,
}

#[derive(Default)]
struct EtatApp {
    serveur: Mutex<Option<Serveur>>,
    ws: Mutex<Option<ConnexionWs>>,
}

// ------------------------------------------------------------ Mode serveur

#[tauri::command]
async fn demarrer_serveur(app: AppHandle, etat: State<'_, EtatApp>) -> Resultat<InfoConnexion> {
    let mut serveur = etat.serveur.lock().await;
    if let Some(s) = serveur.as_ref() {
        return Ok(s.info.clone());
    }
    let dossier = app
        .path()
        .app_data_dir()
        .map_err(texte_erreur)?
        .join("serveur");
    let config = scantock_server::Config {
        dossier_donnees: dossier,
        ..Default::default()
    };
    let s = scantock_server::demarrer(config)
        .await
        .map_err(|e| format!("Impossible de démarrer le serveur intégré : {e:#}"))?;
    let info = s.info.clone();
    *serveur = Some(s);
    Ok(info)
}

#[tauri::command]
async fn arreter_serveur(etat: State<'_, EtatApp>) -> Resultat<()> {
    if let Some(s) = etat.serveur.lock().await.take() {
        s.arreter().await;
    }
    Ok(())
}

#[tauri::command]
async fn info_serveur_local(etat: State<'_, EtatApp>) -> Resultat<Option<InfoConnexion>> {
    Ok(etat.serveur.lock().await.as_ref().map(|s| s.info.clone()))
}

// ------------------------------------------------------------ Découverte mDNS

/// Serveur trouvé sur le réseau local.
#[derive(Debug, Clone, Serialize)]
struct ServeurDecouvert {
    nom: String,
    hote: String,
    adresses: Vec<String>,
    port_http: u16,
    port_https: Option<u16>,
    empreinte: Option<String>,
}

#[tauri::command]
async fn decouvrir_serveurs(duree_ms: Option<u64>) -> Resultat<Vec<ServeurDecouvert>> {
    let duree = Duration::from_millis(duree_ms.unwrap_or(3000).clamp(500, 15000));
    tokio::task::spawn_blocking(move || {
        let demon = mdns_sd::ServiceDaemon::new()
            .map_err(|e| format!("Découverte réseau indisponible : {e}"))?;
        let recepteur = demon
            .browse(scantock_server::reseau::SERVICE_MDNS)
            .map_err(texte_erreur)?;
        let fin = std::time::Instant::now() + duree;
        let mut trouves: BTreeMap<String, ServeurDecouvert> = BTreeMap::new();
        while let Some(reste) = fin.checked_duration_since(std::time::Instant::now()) {
            match recepteur.recv_timeout(reste) {
                Ok(mdns_sd::ServiceEvent::ServiceResolved(s)) => {
                    let mut adresses: Vec<String> =
                        s.get_addresses_v4().iter().map(|a| a.to_string()).collect();
                    adresses.sort();
                    let nom = s
                        .get_fullname()
                        .split("._scantock")
                        .next()
                        .unwrap_or("Scantock")
                        .replace("\\032", " ");
                    let port_http = s
                        .get_property_val_str("http")
                        .and_then(|p| p.parse().ok())
                        .unwrap_or(8080);
                    trouves.insert(
                        s.get_fullname().to_string(),
                        ServeurDecouvert {
                            nom,
                            hote: s.get_hostname().trim_end_matches('.').to_string(),
                            adresses,
                            port_http,
                            port_https: s
                                .get_property_val_str("https")
                                .and_then(|p| p.parse().ok()),
                            empreinte: s.get_property_val_str("fp").map(str::to_string),
                        },
                    );
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        let _ = demon.shutdown();
        Ok(trouves.into_values().collect())
    })
    .await
    .map_err(texte_erreur)?
}

// ------------------------------------------------------------ Requêtes natives

/// Réponse transmise à l'interface (corps en base64).
#[derive(Serialize)]
struct ReponseNative {
    statut: u16,
    type_contenu: String,
    corps: String,
}

/// Progression du téléchargement d'une mise à jour (événement `scantock-maj`).
#[derive(Clone, Serialize)]
struct ProgresMiseAJour {
    /// `telechargement`, `installation` ou `erreur`.
    etat: &'static str,
    pourcentage: u32,
    message: String,
}

/// Seules les pièces jointes des releases publiées du dépôt Scantock sont acceptées.
const PREFIXE_RELEASES: &str = "https://github.com/hugu641/Scantock/releases/download/";

/// Chemin de l'AppImage en cours d'exécution (Linux), seule forme remplaçable sans droits root.
fn chemin_appimage() -> Option<PathBuf> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
}

/// Vrai si l'application peut se mettre à jour toute seule (Windows, ou Linux en AppImage).
#[tauri::command]
fn mise_a_jour_auto_possible() -> bool {
    cfg!(windows) || chemin_appimage().is_some()
}

/// Télécharge la dernière version puis l'installe (Windows : installateur ; Linux : l'AppImage
/// est remplacée sur place puis relancée) : sans navigateur ni page GitHub.
#[tauri::command]
async fn installer_mise_a_jour(app: AppHandle, url: String) -> Resultat<()> {
    let linux = url.ends_with(".AppImage");
    if !url.starts_with(PREFIXE_RELEASES)
        || !(linux || url.ends_with("-setup.exe"))
        || url.contains("..")
    {
        return Err("Adresse de mise à jour non autorisée".into());
    }
    let appimage = chemin_appimage();
    if linux && appimage.is_none() {
        return Err("Mise à jour automatique possible seulement avec l'AppImage".into());
    }
    if !linux && !cfg!(windows) {
        return Err("Installation automatique disponible seulement sous Windows".into());
    }
    let emettre = |etat: &'static str, pourcentage: u32, message: String| {
        let _ = app.emit(
            "scantock-maj",
            ProgresMiseAJour {
                etat,
                pourcentage,
                message,
            },
        );
    };
    let resultat: anyhow::Result<PathBuf> = async {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(1800))
            .build()?;
        let mut reponse = client.get(&url).send().await?;
        if !reponse.status().is_success() {
            anyhow::bail!("téléchargement impossible (HTTP {})", reponse.status());
        }
        let total = reponse.content_length().unwrap_or(0);
        let dossier = std::env::temp_dir().join("scantock-mise-a-jour");
        let _ = std::fs::remove_dir_all(&dossier);
        std::fs::create_dir_all(&dossier)?;
        // Linux : le nouveau fichier est écrit à côté de l'ancien (même disque) pour pouvoir
        // le renommer par-dessus en une seule opération.
        let chemin = match &appimage {
            Some(a) => a.with_extension("AppImage.nouveau"),
            None => dossier.join("scantock-setup.exe"),
        };
        let mut fichier = std::fs::File::create(&chemin)?;
        let (mut recu, mut dernier) = (0u64, 101u32);
        while let Some(morceau) = reponse.chunk().await? {
            std::io::Write::write_all(&mut fichier, &morceau)?;
            recu += morceau.len() as u64;
            if let Some(pct) = (recu * 100).checked_div(total).map(|p| p as u32) {
                if pct != dernier {
                    dernier = pct;
                    emettre("telechargement", pct, String::new());
                }
            }
        }
        drop(fichier);
        if recu < 1_000_000 {
            anyhow::bail!("fichier téléchargé incomplet");
        }
        Ok(chemin)
    }
    .await;
    match resultat {
        Ok(chemin) => {
            emettre("installation", 100, String::new());
            if let Some(actuelle) = appimage {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(&chemin, std::fs::Permissions::from_mode(0o755))
                        .map_err(texte_erreur)?;
                }
                std::fs::rename(&chemin, &actuelle).map_err(texte_erreur)?;
                std::process::Command::new(&actuelle)
                    .spawn()
                    .map_err(texte_erreur)?;
                tokio::time::sleep(Duration::from_millis(800)).await;
                app.exit(0);
                return Ok(());
            }
            // /P : installation avec simple barre de progression ; /R : relance Scantock ensuite.
            std::process::Command::new(&chemin)
                .args(["/P", "/R"])
                .spawn()
                .map_err(texte_erreur)?;
            // L'installateur ne peut pas remplacer l'application tant qu'elle tourne.
            tokio::time::sleep(Duration::from_millis(1500)).await;
            app.exit(0);
            Ok(())
        }
        Err(e) => {
            let message = e.to_string();
            emettre("erreur", 0, message.clone());
            Err(message)
        }
    }
}

#[tauri::command]
async fn requete_native(
    methode: String,
    url: String,
    entetes: Vec<(String, String)>,
    corps: Option<String>,
    empreinte: Option<String>,
) -> Resultat<ReponseNative> {
    let corps = match corps {
        Some(c) => B64.decode(c).map_err(texte_erreur)?,
        None => Vec::new(),
    };
    let r = reseau::requete(&methode, &url, &entetes, corps, empreinte.as_deref())
        .await
        .map_err(|e| format!("{e:#}"))?;
    Ok(ReponseNative {
        statut: r.statut,
        type_contenu: r.type_contenu,
        corps: B64.encode(&r.corps),
    })
}

#[derive(Serialize)]
struct ResultatSonde {
    empreinte: Option<String>,
}

#[tauri::command]
async fn sonder_serveur(url: String) -> Resultat<ResultatSonde> {
    let empreinte = reseau::sonder(&url).await.map_err(|e| format!("{e:#}"))?;
    Ok(ResultatSonde { empreinte })
}

// ------------------------------------------------------------ WebSocket natif

/// Message transmis à l'interface (événement `scantock-ws`).
#[derive(Clone, Serialize)]
struct MessageWs {
    #[serde(rename = "type")]
    type_message: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    texte: Option<String>,
}

#[tauri::command]
async fn ws_connecter(
    app: AppHandle,
    etat: State<'_, EtatApp>,
    url: String,
    empreinte: Option<String>,
) -> Resultat<()> {
    // Une seule connexion à la fois.
    if let Some(c) = etat.ws.lock().await.take() {
        c.tache.abort();
    }
    let requete = url.as_str().into_client_request().map_err(texte_erreur)?;
    let uri = requete.uri().clone();
    let (envoi, mut a_envoyer) = mpsc::unbounded_channel::<Message>();
    let emettre = move |type_message: &'static str, texte: Option<String>| {
        let _ = app.emit(
            "scantock-ws",
            MessageWs {
                type_message,
                texte,
            },
        );
    };
    let tache = tokio::spawn(async move {
        let resultat: anyhow::Result<()> = async {
            let (flux, _) = reseau::connecter(&uri, empreinte.as_deref()).await?;
            let (ws, _) = tokio_tungstenite::client_async(requete, flux).await?;
            emettre("ouvert", None);
            let (mut sortie, mut entree) = ws.split();
            loop {
                tokio::select! {
                    m = entree.next() => match m {
                        Some(Ok(Message::Text(t))) => emettre("message", Some(t.to_string())),
                        Some(Ok(Message::Close(_))) | None => break,
                        Some(Ok(_)) => {}
                        Some(Err(e)) => return Err(e.into()),
                    },
                    m = a_envoyer.recv() => match m {
                        Some(m) => sortie.send(m).await?,
                        None => break,
                    },
                }
            }
            Ok(())
        }
        .await;
        if let Err(e) = resultat {
            tracing::debug!("WebSocket fermé : {e:#}");
        }
        emettre("ferme", None);
    });
    *etat.ws.lock().await = Some(ConnexionWs { envoi, tache });
    Ok(())
}

#[tauri::command]
async fn ws_envoyer(etat: State<'_, EtatApp>, texte: String) -> Resultat<()> {
    if let Some(c) = etat.ws.lock().await.as_ref() {
        let _ = c.envoi.send(Message::Text(texte.into()));
    }
    Ok(())
}

#[tauri::command]
async fn ws_fermer(etat: State<'_, EtatApp>) -> Resultat<()> {
    if let Some(c) = etat.ws.lock().await.take() {
        let _ = c.envoi.send(Message::Close(None));
        // Laisse un court instant pour fermer proprement, puis interrompt.
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(500)).await;
            c.tache.abort();
        });
    }
    Ok(())
}

// ------------------------------------------------------------ Arrière-plan (PC)

/// Réaffiche la fenêtre principale (depuis l'icône, une alerte ou un second lancement).
#[cfg(desktop)]
fn montrer_principale(app: &tauri::AppHandle, route: Option<&str>) {
    use tauri::{Emitter, Manager};
    if let Some(f) = app.get_webview_window("main") {
        let _ = f.show();
        let _ = f.unminimize();
        let _ = f.set_focus();
        if let Some(r) = route {
            let _ = app.emit("scantock-aller", r.to_string());
        }
    }
}

#[tauri::command]
async fn ouvrir_principale(app: tauri::AppHandle, route: Option<String>) {
    #[cfg(desktop)]
    montrer_principale(&app, route.as_deref());
    #[cfg(not(desktop))]
    let _ = (app, route);
}

// NB : les commandes qui créent ou détruisent une fenêtre sont `async`. Sous Windows, une
// commande synchrone qui crée une fenêtre bloque le fil principal (l'application se fige).

/// Crée (ou remplace) une petite fenêtre sans bordure, toujours au premier plan, dans le
/// coin bas-droit de l'écran. Ce n'est pas une notification Windows : le mode
/// « Ne pas déranger » ne peut donc pas la masquer.
#[cfg(desktop)]
fn fenetre_coin(
    app: &tauri::AppHandle,
    etiquette: &str,
    page: &str,
    largeur: f64,
    hauteur: f64,
    decalage_bas: f64,
) -> Result<(), String> {
    use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
    if let Some(ancienne) = app.get_webview_window(etiquette) {
        let _ = ancienne.destroy();
    }
    // Zone de travail de l'écran principal (sans la barre des tâches), en pixels logiques.
    let (x, y) = match app.primary_monitor() {
        Ok(Some(m)) => {
            let echelle = m.scale_factor();
            let zone = m.work_area();
            let droite = f64::from(zone.position.x) + f64::from(zone.size.width);
            let bas = f64::from(zone.position.y) + f64::from(zone.size.height);
            (
                droite / echelle - largeur - 4.0,
                bas / echelle - hauteur - 4.0 - decalage_bas,
            )
        }
        _ => (100.0, 100.0),
    };
    // Fenêtre transparente : la page dessine elle-même une carte arrondie avec son ombre.
    WebviewWindowBuilder::new(app, etiquette, WebviewUrl::App(page.into()))
        .title("Scantock")
        .inner_size(largeur, hauteur)
        .position(x, y)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .build()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(desktop)]
fn encoder(texte: &str) -> String {
    let mut sortie = String::new();
    for o in texte.bytes() {
        if o.is_ascii_alphanumeric() || b"-_.~".contains(&o) {
            sortie.push(o as char);
        } else {
            sortie.push_str(&format!("%{o:02X}"));
        }
    }
    sortie
}

/// Dernier état de la pastille (nombre d'articles, dont en rupture) : évite de
/// recréer la fenêtre quand rien n'a changé.
#[cfg(desktop)]
static PASTILLE: std::sync::Mutex<(u32, u32)> = std::sync::Mutex::new((0, 0));

/// Hauteur réservée à la pastille sous l'alerte (0 si elle n'est pas affichée).
#[cfg(desktop)]
fn place_pastille() -> f64 {
    if PASTILLE.lock().map(|p| p.0 > 0).unwrap_or(false) {
        76.0
    } else {
        0.0
    }
}

/// Alerte « maison » (fenêtre Scantock, pas une notification Windows). `donnees` est
/// le JSON des alertes à afficher ; la page se ferme seule après quelques secondes.
#[tauri::command]
async fn afficher_alerte(
    app: tauri::AppHandle,
    donnees: String,
    hauteur: f64,
) -> Result<(), String> {
    #[cfg(desktop)]
    {
        if donnees.len() > 16_000 {
            return Err("Alerte trop longue".into());
        }
        let hauteur = hauteur.clamp(140.0, 420.0);
        let page = format!("alerte.html?d={}", encoder(&donnees));
        fenetre_coin(&app, "alerte", &page, 400.0, hauteur, place_pastille())
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, donnees, hauteur);
        Ok(())
    }
}

/// Pastille d'alerte dans le coin de l'écran tant qu'il manque du stock ; 0 la retire.
#[tauri::command]
async fn maj_pastille(
    app: tauri::AppHandle,
    nombre: u32,
    ruptures: Option<u32>,
) -> Result<(), String> {
    #[cfg(desktop)]
    {
        use tauri::Manager;
        let ruptures = ruptures.unwrap_or(0).min(nombre);
        let existe = app.get_webview_window("pastille").is_some();
        if let Ok(mut p) = PASTILLE.lock() {
            if *p == (nombre, ruptures) && (existe || nombre == 0) {
                return Ok(());
            }
            *p = (nombre, ruptures);
        }
        if nombre == 0 {
            if let Some(f) = app.get_webview_window("pastille") {
                let _ = f.destroy();
            }
            return Ok(());
        }
        fenetre_coin(
            &app,
            "pastille",
            &format!("pastille.html?n={nombre}&r={ruptures}"),
            72.0,
            72.0,
            0.0,
        )
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, nombre, ruptures);
        Ok(())
    }
}

#[tauri::command]
async fn fermer_fenetre(app: tauri::AppHandle, etiquette: String) {
    use tauri::Manager;
    if let Some(f) = app.get_webview_window(&etiquette) {
        let _ = f.destroy();
    }
}

#[cfg(desktop)]
fn installer_icone(app: &tauri::App) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    let ouvrir = MenuItem::with_id(app, "ouvrir", "Ouvrir Scantock", true, None::<&str>)?;
    let quitter = MenuItem::with_id(app, "quitter", "Quitter", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&ouvrir, &quitter])?;
    let mut icone = TrayIconBuilder::new()
        .tooltip("Scantock")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, ev| match ev.id.as_ref() {
            "ouvrir" => montrer_principale(app, None),
            "quitter" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|icone, ev| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = ev
            {
                montrer_principale(icone.app_handle(), None);
            }
        });
    if let Some(i) = app.default_window_icon() {
        icone = icone.icon(i.clone());
    }
    icone.build(app)?;
    Ok(())
}

// ------------------------------------------------------------ Démarrage

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Mise à jour terminée : l'installateur téléchargé ne doit pas rester sur le PC.
    let _ = std::fs::remove_dir_all(std::env::temp_dir().join("scantock-mise-a-jour"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info,mdns_sd=warn")),
        )
        .try_init();

    let constructeur = tauri::Builder::default();
    #[cfg(desktop)]
    let constructeur = constructeur
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            montrer_principale(app, None);
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--arriere-plan"]),
        ))
        .setup(|app| {
            installer_icone(app)?;
            // Lancé par Windows au démarrage de la session : on reste discret.
            if std::env::args().any(|a| a == "--arriere-plan") {
                use tauri::Manager;
                if let Some(f) = app.get_webview_window("main") {
                    let _ = f.hide();
                }
            }
            Ok(())
        })
        .on_window_event(|fenetre, ev| {
            // Fermer la fenêtre principale la masque : l'application reste active en
            // arrière-plan (icône près de l'horloge) pour continuer à alerter.
            if fenetre.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { api, .. } = ev {
                    api.prevent_close();
                    let _ = fenetre.hide();
                }
            }
        });
    let constructeur = constructeur
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .manage(EtatApp::default());
    #[cfg(mobile)]
    let constructeur = constructeur.plugin(tauri_plugin_barcode_scanner::init());

    let resultat = constructeur
        .invoke_handler(tauri::generate_handler![
            lire_config,
            ecrire_config,
            demarrer_serveur,
            arreter_serveur,
            info_serveur_local,
            decouvrir_serveurs,
            requete_native,
            installer_mise_a_jour,
            mise_a_jour_auto_possible,
            ouvrir_principale,
            afficher_alerte,
            maj_pastille,
            fermer_fenetre,
            sonder_serveur,
            ws_connecter,
            ws_envoyer,
            ws_fermer,
        ])
        .run(tauri::generate_context!());
    if let Err(e) = resultat {
        eprintln!("Erreur au lancement de Scantock : {e}");
    }
}
