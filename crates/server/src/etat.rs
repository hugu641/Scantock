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
    /// Un mouvement vient de faire passer un produit sous son seuil d'alerte
    /// (ou en rupture). Sert aux notifications natives des applications.
    AlerteStock {
        produit_id: i64,
        nom: String,
        quantite: f64,
        seuil: f64,
        unite: String,
        /// Vrai s'il ne reste plus rien (stock ≤ 0).
        rupture: bool,
    },
    /// Un téléphone vient d'ouvrir le lien de scan à distance d'un PC.
    TelephoneConnecte { session: String },
    /// Un code a été scanné par un téléphone appairé à un PC.
    /// `appliquer` : vrai si le PC doit appliquer son action (ajouter, retirer…) ;
    /// faux si l'action est choisie sur le téléphone (le PC affiche seulement la fiche).
    ScanDistant {
        session: String,
        code: String,
        appliquer: bool,
    },
    /// Création d'un article inconnu : réservée par le « telephone » ou le « pc »,
    /// ou libérée (`ou` vide). Un seul des deux peut créer l'article.
    CreationDistante {
        session: String,
        code: String,
        ou: Option<String>,
    },
}

/// Appairage « téléphone douchette » : le téléphone envoie ses scans à un PC.
#[derive(Debug, Clone)]
pub struct Appairage {
    /// Identifiant public de la session (diffusé dans les événements).
    pub session: String,
    /// Utilisateur du PC qui a créé l'appairage.
    pub utilisateur: String,
    /// Son identifiant (auteur des articles créés depuis le téléphone).
    pub utilisateur_id: i64,
    /// Vrai si cet utilisateur peut créer des articles (rôle utilisateur ou admin).
    pub peut_creer: bool,
    /// Créations en cours : code → (« telephone » ou « pc », date de réservation).
    pub creations: HashMap<String, (String, Instant)>,
    pub expire: Instant,
    /// Nom du poste de scan pour un lien permanent (QR imprimé), sinon `None`.
    pub poste: Option<String>,
}

impl Appairage {
    /// Vrai tant que le lien fonctionne (un poste de scan n'expire jamais).
    fn valide(&self, maintenant: Instant) -> bool {
        self.poste.is_some() || self.expire > maintenant
    }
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
    /// Adresses annoncées (QR, affichage) : publiques si configurées, sinon locales.
    /// La première est la recommandée.
    pub adresses: Vec<AdresseConnexion>,
    /// Adresses du réseau local détectées (toujours fournies, même quand une URL
    /// publique est configurée). L'application les essaie automatiquement : la
    /// connexion fonctionne ainsi à la maison (adresse locale) comme à distance
    /// (adresse publique), sans réglage manuel.
    #[serde(default)]
    pub adresses_locales: Vec<String>,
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
    /// Fichiers en cours d'import (assistant), indexés par un jeton.
    imports: Mutex<HashMap<String, FichierImport>>,
}

/// Fichier lu par l'assistant d'import, gardé le temps de régler l'import.
#[derive(Clone)]
pub struct FichierImport {
    pub nom: String,
    pub feuilles: Arc<Vec<scantock_core::import_fichier::Feuille>>,
    pub depuis: Instant,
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
/// Durée maximale d'une réservation de création (abandon sans réponse).
const DUREE_RESERVATION: Duration = Duration::from_secs(10 * 60);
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
            imports: Mutex::new(HashMap::new()),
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
    pub fn creer_appairage(
        &self,
        utilisateur: &scantock_core::modeles::Utilisateur,
    ) -> Result<(String, String), Erreur> {
        let mut a = self
            .appairages
            .lock()
            .map_err(|_| Erreur::Interne("verrou empoisonné".into()))?;
        let maintenant = Instant::now();
        a.retain(|_, x| x.valide(maintenant));
        if a.values().filter(|x| x.poste.is_none()).count() >= APPAIRAGES_MAX {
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
                utilisateur: utilisateur.nom.clone(),
                utilisateur_id: utilisateur.id,
                peut_creer: utilisateur.role >= scantock_core::modeles::Role::Utilisateur,
                creations: HashMap::new(),
                expire: maintenant + DUREE_APPAIRAGE,
                poste: None,
            },
        );
        Ok((jeton, session))
    }

    /// Appairage valide correspondant à un jeton.
    pub fn appairage(&self, jeton: &str) -> Option<Appairage> {
        let a = self.appairages.lock().ok()?;
        a.get(jeton).filter(|x| x.valide(Instant::now())).cloned()
    }

    /// Réserve la création d'un article inconnu pour le « telephone » ou le « pc ».
    /// Refusé si l'autre appareil a déjà commencé.
    pub fn reserver_creation(&self, jeton: &str, code: &str, ou: &str) -> Result<(), Erreur> {
        let mut a = self
            .appairages
            .lock()
            .map_err(|_| Erreur::Interne("verrou empoisonné".into()))?;
        let app = a
            .get_mut(jeton)
            .filter(|x| x.valide(Instant::now()))
            .ok_or_else(|| Erreur::introuvable("Appairage expiré"))?;
        let maintenant = Instant::now();
        app.creations
            .retain(|_, (_, depuis)| maintenant.duration_since(*depuis) < DUREE_RESERVATION);
        if let Some((autre, _)) = app.creations.get(code) {
            if autre != ou {
                return Err(Erreur::conflit(if autre == "telephone" {
                    "Création déjà en cours sur le téléphone"
                } else {
                    "Création déjà en cours sur le PC"
                }));
            }
        }
        app.creations
            .insert(code.to_string(), (ou.to_string(), maintenant));
        Ok(())
    }

    /// Appareil qui crée actuellement l'article de ce code, s'il y en a un.
    pub fn creation_en_cours(&self, jeton: &str, code: &str) -> Option<String> {
        let a = self.appairages.lock().ok()?;
        let (ou, depuis) = a.get(jeton)?.creations.get(code)?;
        (depuis.elapsed() < DUREE_RESERVATION).then(|| ou.clone())
    }

    /// Libère la réservation d'un code (création terminée ou abandonnée).
    pub fn liberer_creation(&self, jeton: &str, code: &str) {
        if let Ok(mut a) = self.appairages.lock() {
            if let Some(app) = a.get_mut(jeton) {
                app.creations.remove(code);
            }
        }
    }

    /// Libère un code dans tous les appairages (article créé depuis n'importe où).
    pub fn liberer_code_partout(&self, codes: &[String]) {
        if let Ok(mut a) = self.appairages.lock() {
            for app in a.values_mut() {
                for c in codes {
                    app.creations.remove(c);
                }
            }
        }
    }

    /// Met fin à un appairage temporaire (un poste de scan se supprime dans les Réglages).
    pub fn supprimer_appairage(&self, jeton: &str) {
        if let Ok(mut a) = self.appairages.lock() {
            if a.get(jeton).is_some_and(|x| x.poste.is_none()) {
                a.remove(jeton);
            }
        }
    }

    /// Recharge les postes de scan (liens permanents) depuis la base.
    /// À appeler au démarrage et après chaque changement de poste ou d'utilisateur.
    pub async fn recharger_postes(&self) -> Result<(), Erreur> {
        let postes = self.base.postes_scan().await?;
        let mut a = self
            .appairages
            .lock()
            .map_err(|_| Erreur::Interne("verrou empoisonné".into()))?;
        let maintenant = Instant::now();
        // Conserve les créations en cours des postes inchangés.
        let mut anciens: HashMap<String, Appairage> = HashMap::new();
        a.retain(|jeton, x| {
            if x.poste.is_some() {
                anciens.insert(jeton.clone(), x.clone());
                false
            } else {
                true
            }
        });
        for p in postes {
            let ancien = anciens.remove(&p.jeton);
            a.insert(
                p.jeton.clone(),
                Appairage {
                    session: ancien
                        .as_ref()
                        .map(|x| x.session.clone())
                        .unwrap_or_else(|| hex::encode(rand::random::<[u8; 8]>())),
                    utilisateur: p.utilisateur,
                    utilisateur_id: p.utilisateur_id,
                    peut_creer: p.role >= scantock_core::modeles::Role::Utilisateur,
                    creations: ancien.map(|x| x.creations).unwrap_or_default(),
                    expire: maintenant,
                    poste: Some(p.nom),
                },
            );
        }
        Ok(())
    }
}

/// Durée de conservation d'un fichier en cours d'import.
const DUREE_IMPORT: Duration = Duration::from_secs(30 * 60);

impl Etat {
    /// Garde un fichier lu par l'assistant d'import ; renvoie son jeton.
    pub fn garder_import(
        &self,
        nom: String,
        feuilles: Vec<scantock_core::import_fichier::Feuille>,
    ) -> String {
        let jeton = hex::encode(rand::random::<[u8; 12]>());
        if let Ok(mut m) = self.imports.lock() {
            m.retain(|_, f| f.depuis.elapsed() < DUREE_IMPORT);
            // Au plus quelques fichiers en mémoire.
            while m.len() >= 8 {
                let plus_ancien = m
                    .iter()
                    .min_by_key(|(_, f)| f.depuis)
                    .map(|(k, _)| k.clone());
                match plus_ancien {
                    Some(k) => m.remove(&k),
                    None => break,
                };
            }
            m.insert(
                jeton.clone(),
                FichierImport {
                    nom,
                    feuilles: Arc::new(feuilles),
                    depuis: Instant::now(),
                },
            );
        }
        jeton
    }

    /// Remplace les feuilles d'un fichier en cours d'import (lecture par l'IA…).
    pub fn maj_import(&self, jeton: &str, feuilles: Vec<scantock_core::import_fichier::Feuille>) {
        if let Ok(mut m) = self.imports.lock() {
            if let Some(f) = m.get_mut(jeton) {
                f.feuilles = Arc::new(feuilles);
                f.depuis = Instant::now();
            }
        }
    }

    /// Fichier en cours d'import.
    pub fn fichier_import(&self, jeton: &str) -> Option<FichierImport> {
        let m = self.imports.lock().ok()?;
        m.get(jeton)
            .filter(|f| f.depuis.elapsed() < DUREE_IMPORT)
            .cloned()
    }

    /// Oublie un fichier importé.
    pub fn oublier_import(&self, jeton: &str) {
        if let Ok(mut m) = self.imports.lock() {
            m.remove(jeton);
        }
    }
}
