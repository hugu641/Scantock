//! État partagé entre toutes les requêtes du serveur.

use std::collections::HashMap;
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::sync::broadcast;

use scantock_core::{Base, Erreur};

/// Événement diffusé en temps réel à tous les clients WebSocket.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Evenement {
    /// Un produit a été créé ou modifié (le produit complet est joint).
    Produit(scantock_core::modeles::Produit),
    /// Un produit a été supprimé.
    ProduitSupprime { id: i64 },
    /// Un mouvement a été enregistré.
    Mouvement(scantock_core::modeles::Mouvement),
    /// Les catégories ou emplacements ont changé.
    Referentiels,
    /// Les réglages ont changé.
    Reglages,
    /// La liste des utilisateurs a changé.
    Utilisateurs,
    /// Changement massif (import, restauration) : les clients doivent tout recharger.
    Recharger,
    /// Nombre d'appareils connectés en temps réel.
    Clients { nombre: usize },
    /// Un téléphone vient d'ouvrir le lien de scan à distance d'un PC.
    TelephoneConnecte { session: String },
    /// Un code a été scanné par un téléphone appairé à un PC.
    ScanDistant { session: String, code: String },
}

/// Appairage « téléphone douchette » : le téléphone envoie ses scans à un PC.
#[derive(Debug, Clone)]
pub struct Appairage {
    /// Identifiant public de la session (diffusé dans les événements).
    pub session: String,
    /// Utilisateur du PC qui a créé l'appairage.
    pub utilisateur: String,
    pub expire: Instant,
}

/// Une adresse de connexion au serveur.
#[derive(Debug, Clone, Serialize)]
pub struct AdresseConnexion {
    /// URL de l'interface (ex : `https://192.168.1.10:8443`).
    pub url: String,
    /// Contenu du QR de connexion (URL + empreinte du certificat).
    pub qr: String,
}

/// Informations pour connecter un appareil au serveur.
#[derive(Debug, Clone, Serialize, Default)]
pub struct InfoConnexion {
    /// Adresses utilisables sur le réseau local (la première est la recommandée).
    pub adresses: Vec<AdresseConnexion>,
    /// Empreinte SHA-256 du certificat HTTPS (hexadécimal), si HTTPS est actif.
    pub empreinte: Option<String>,
    pub port_http: u16,
    pub port_https: Option<u16>,
    /// Nom d'hôte de la machine.
    pub hote: String,
}

/// Limiteur de tentatives de connexion par utilisateur.
#[derive(Default)]
struct Tentatives {
    echecs: u32,
    bloque_jusqua: Option<Instant>,
}

/// Contenu de l'état partagé.
pub struct Interne {
    pub base: Base,
    pub dossier_donnees: PathBuf,
    pub evenements: broadcast::Sender<Evenement>,
    pub connexion: InfoConnexion,
    clients: AtomicUsize,
    tentatives: Mutex<HashMap<i64, Tentatives>>,
    /// Appairages de scan à distance, indexés par leur jeton secret.
    appairages: Mutex<HashMap<String, Appairage>>,
}

/// État partagé (peu coûteux à cloner).
#[derive(Clone)]
pub struct Etat(Arc<Interne>);

impl Deref for Etat {
    type Target = Interne;
    fn deref(&self) -> &Interne {
        &self.0
    }
}

/// Durée de validité d'un appairage de scan à distance.
const DUREE_APPAIRAGE: Duration = Duration::from_secs(12 * 3600);
/// Nombre maximal d'appairages simultanés.
const APPAIRAGES_MAX: usize = 100;

/// Nombre d'échecs de PIN avant blocage temporaire.
const ECHECS_MAX: u32 = 5;
/// Durée du blocage après trop d'échecs.
const DUREE_BLOCAGE: Duration = Duration::from_secs(60);

impl Etat {
    /// Crée l'état du serveur.
    pub fn nouveau(base: Base, dossier_donnees: PathBuf, connexion: InfoConnexion) -> Self {
        let (evenements, _) = broadcast::channel(256);
        Self(Arc::new(Interne {
            base,
            dossier_donnees,
            evenements,
            connexion,
            clients: AtomicUsize::new(0),
            tentatives: Mutex::new(HashMap::new()),
            appairages: Mutex::new(HashMap::new()),
        }))
    }

    /// Diffuse un événement à tous les clients connectés (ignoré s'il n'y en a aucun).
    pub fn diffuser(&self, e: Evenement) {
        let _ = self.evenements.send(e);
    }

    /// Dossier des photos de produits.
    pub fn dossier_photos(&self) -> PathBuf {
        self.dossier_donnees.join("photos")
    }

    /// Un client WebSocket vient de se connecter / déconnecter.
    pub fn client_connecte(&self, delta: isize) {
        let n = if delta >= 0 {
            self.clients.fetch_add(1, Ordering::SeqCst) + 1
        } else {
            self.clients
                .fetch_sub(1, Ordering::SeqCst)
                .saturating_sub(1)
        };
        self.diffuser(Evenement::Clients { nombre: n });
    }

    /// Nombre de clients temps réel connectés.
    pub fn nombre_clients(&self) -> usize {
        self.clients.load(Ordering::SeqCst)
    }

    /// Vérifie qu'un utilisateur n'est pas bloqué après trop d'échecs.
    pub fn verifier_blocage(&self, utilisateur_id: i64) -> Result<(), Erreur> {
        let mut t = self
            .tentatives
            .lock()
            .map_err(|_| Erreur::Interne("verrou empoisonné".into()))?;
        if let Some(entree) = t.get_mut(&utilisateur_id) {
            if let Some(jusqua) = entree.bloque_jusqua {
                let maintenant = Instant::now();
                if jusqua > maintenant {
                    return Err(Erreur::TropDeTentatives(
                        (jusqua - maintenant).as_secs() + 1,
                    ));
                }
                entree.bloque_jusqua = None;
                entree.echecs = 0;
            }
        }
        Ok(())
    }

    /// Enregistre le résultat d'une tentative de connexion.
    pub fn noter_tentative(&self, utilisateur_id: i64, reussie: bool) {
        if let Ok(mut t) = self.tentatives.lock() {
            if reussie {
                t.remove(&utilisateur_id);
            } else {
                let entree = t.entry(utilisateur_id).or_default();
                entree.echecs += 1;
                if entree.echecs >= ECHECS_MAX {
                    entree.bloque_jusqua = Some(Instant::now() + DUREE_BLOCAGE);
                }
            }
        }
    }
}

impl Etat {
    /// Crée un appairage de scan à distance. Renvoie (jeton secret, session publique).
    pub fn creer_appairage(&self, utilisateur: &str) -> Result<(String, String), Erreur> {
        let mut a = self
            .appairages
            .lock()
            .map_err(|_| Erreur::Interne("verrou empoisonné".into()))?;
        let maintenant = Instant::now();
        a.retain(|_, x| x.expire > maintenant);
        if a.len() >= APPAIRAGES_MAX {
            return Err(Erreur::invalide(
                "Trop d'appairages en cours, réessayez plus tard",
            ));
        }
        let jeton = hex::encode(rand::random::<[u8; 24]>());
        let session = hex::encode(rand::random::<[u8; 8]>());
        a.insert(
            jeton.clone(),
            Appairage {
                session: session.clone(),
                utilisateur: utilisateur.to_string(),
                expire: maintenant + DUREE_APPAIRAGE,
            },
        );
        Ok((jeton, session))
    }

    /// Appairage valide correspondant à un jeton.
    pub fn appairage(&self, jeton: &str) -> Option<Appairage> {
        let a = self.appairages.lock().ok()?;
        a.get(jeton).filter(|x| x.expire > Instant::now()).cloned()
    }

    /// Met fin à un appairage.
    pub fn supprimer_appairage(&self, jeton: &str) {
        if let Ok(mut a) = self.appairages.lock() {
            a.remove(jeton);
        }
    }
}
