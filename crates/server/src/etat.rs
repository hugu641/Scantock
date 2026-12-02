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
