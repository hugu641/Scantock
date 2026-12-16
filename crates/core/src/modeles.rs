//! Structures de données échangées entre la base, l'API et l'interface.

use serde::{Deserialize, Serialize};

/// Catégorie de produits (ex : Visserie, Électricité...).
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, PartialEq)]
pub struct Categorie {
    pub id: i64,
    pub nom: String,
    pub couleur: String,
}

/// Données pour créer / modifier une catégorie.
#[derive(Debug, Clone, Deserialize)]
pub struct NouvelleCategorie {
    pub nom: String,
    #[serde(default)]
    pub couleur: Option<String>,
}

/// Emplacement physique (étagère, bac, réserve...).
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, PartialEq)]
pub struct Emplacement {
    pub id: i64,
    pub nom: String,
    pub description: String,
}

/// Données pour créer / modifier un emplacement.
#[derive(Debug, Clone, Deserialize)]
pub struct NouvelEmplacement {
    pub nom: String,
    #[serde(default)]
    pub description: Option<String>,
}

/// Champ personnalisé clé / valeur attaché à un produit.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Champ {
    pub cle: String,
    pub valeur: String,
}

/// Produit tel que stocké en base (sans les tables liées).
#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct LigneProduit {
    pub id: i64,
    pub code: String,
    pub nom: String,
    pub description: String,
    pub categorie_id: Option<i64>,
    pub emplacement_id: Option<i64>,
    pub unite: String,
    pub quantite: f64,
    pub seuil_min: f64,
    pub prix_achat: Option<f64>,
    pub photo: Option<String>,
    pub cree_le: String,
    pub modifie_le: String,
    pub categorie_nom: Option<String>,
    pub categorie_couleur: Option<String>,
    pub emplacement_nom: Option<String>,
}

/// Produit complet renvoyé par l'API.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Produit {
    pub id: i64,
    /// Code principal.
    pub code: String,
    /// Tous les codes associés (dont le code principal).
    pub codes: Vec<String>,
    pub nom: String,
    pub description: String,
    pub categorie_id: Option<i64>,
    pub categorie_nom: Option<String>,
    pub categorie_couleur: Option<String>,
    pub emplacement_id: Option<i64>,
    pub emplacement_nom: Option<String>,
    pub unite: String,
    pub quantite: f64,
    pub seuil_min: f64,
    pub prix_achat: Option<f64>,
    /// Nom du fichier photo (servi par l'API), s'il existe.
    pub photo: Option<String>,
    pub champs: Vec<Champ>,
    /// Vrai si la quantité est inférieure ou égale au seuil minimum.
    pub stock_bas: bool,
    pub cree_le: String,
    pub modifie_le: String,
}

/// Données pour créer ou modifier un produit.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct DonneesProduit {
    /// Code principal ; s'il est vide, un code interne `STK-xxxxxx` est généré.
    #[serde(default)]
    pub code: Option<String>,
    /// Codes secondaires (EAN fabricant, ancien code...).
    #[serde(default)]
    pub codes_secondaires: Option<Vec<String>>,
    pub nom: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub categorie_id: Option<i64>,
    #[serde(default)]
    pub emplacement_id: Option<i64>,
    #[serde(default)]
    pub unite: Option<String>,
    /// Quantité initiale (création uniquement : ensuite, passer par les mouvements).
    #[serde(default)]
    pub quantite: Option<f64>,
    #[serde(default)]
    pub seuil_min: Option<f64>,
    #[serde(default)]
    pub prix_achat: Option<f64>,
    #[serde(default)]
    pub champs: Option<Vec<Champ>>,
}

/// Type de mouvement de stock.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TypeMouvement {
    /// Ajout de stock.
    Entree,
    /// Retrait de stock (jamais en dessous de zéro).
    Sortie,
    /// Comptage : la quantité devient la valeur saisie.
    Inventaire,
    /// Déplacement du produit vers un autre emplacement.
    Transfert,
}

impl TypeMouvement {
    /// Représentation stockée en base.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Entree => "entree",
            Self::Sortie => "sortie",
            Self::Inventaire => "inventaire",
            Self::Transfert => "transfert",
        }
    }
}

/// Demande de mouvement envoyée par un client.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DemandeMouvement {
    #[serde(rename = "type")]
    pub type_mouvement: TypeMouvement,
    /// Quantité (entrée / sortie) ou quantité comptée (inventaire).
    #[serde(default)]
    pub quantite: f64,
    /// Emplacement de destination (transfert uniquement).
    #[serde(default)]
    pub emplacement_id: Option<i64>,
    #[serde(default)]
    pub note: Option<String>,
}

/// Mouvement de stock enregistré.
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow, PartialEq)]
pub struct Mouvement {
    pub id: i64,
    pub produit_id: Option<i64>,
    pub produit_nom: String,
    pub produit_code: String,
    #[sqlx(rename = "type")]
    #[serde(rename = "type")]
    pub type_mouvement: String,
    pub quantite: f64,
    pub stock_avant: f64,
    pub stock_apres: f64,
    pub emplacement_source: Option<String>,
    pub emplacement_dest: Option<String>,
    pub utilisateur_id: Option<i64>,
    pub utilisateur_nom: String,
    pub note: String,
    pub date: String,
}

/// Filtres de l'historique des mouvements.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct FiltreMouvements {
    pub produit_id: Option<i64>,
    pub utilisateur_id: Option<i64>,
    #[serde(rename = "type")]
    pub type_mouvement: Option<String>,
    /// Date minimale (ISO 8601, ex : 2025-01-31).
    pub depuis: Option<String>,
    /// Date maximale incluse (ISO 8601).
    pub jusqua: Option<String>,
    /// Recherche texte sur le nom / code du produit ou la note.
    pub q: Option<String>,
    pub limite: Option<i64>,
    pub decalage: Option<i64>,
    /// Limite d'accès de l'utilisateur (renseignée par le serveur, jamais par le client).
    #[serde(skip)]
    pub portee: Option<Vec<i64>>,
}

/// Filtres de la liste des produits.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct FiltreProduits {
    /// Recherche texte (nom, code, description).
    pub q: Option<String>,
    pub categorie_id: Option<i64>,
    pub emplacement_id: Option<i64>,
    /// Ne garder que les produits sous le seuil.
    pub stock_bas: Option<bool>,
    /// Limite d'accès de l'utilisateur (renseignée par le serveur, jamais par le client).
    #[serde(skip)]
    pub portee: Option<Vec<i64>>,
    /// Tri : `nom`, `quantite`, `modifie_le`, `code`, `valeur`.
    pub tri: Option<String>,
    /// Ordre : `asc` ou `desc`.
    pub ordre: Option<String>,
}

/// Rôle d'un utilisateur.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Lecture seule.
    Lecture,
    /// Peut faire des mouvements et gérer les produits.
    Utilisateur,
    /// Accès complet (utilisateurs, réglages, restauration).
    Admin,
}

impl Role {
    /// Représentation stockée en base.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Admin => "admin",
            Self::Utilisateur => "utilisateur",
            Self::Lecture => "lecture",
        }
    }

    /// Lit un rôle depuis la base.
    pub fn depuis_str(s: &str) -> Option<Self> {
        match s {
            "admin" => Some(Self::Admin),
            "utilisateur" => Some(Self::Utilisateur),
            "lecture" => Some(Self::Lecture),
            _ => None,
        }
    }
}

/// Utilisateur (sans le hash du PIN).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Utilisateur {
    pub id: i64,
    pub nom: String,
    pub role: Role,
    pub cree_le: String,
    /// Vrai si l'accès est limité à certains emplacements (jamais pour un admin).
    #[serde(default)]
    pub restreint: bool,
    /// Emplacements visibles quand `restreint` est vrai.
    #[serde(default)]
    pub emplacements: Vec<i64>,
}

impl Utilisateur {
    /// Emplacements accessibles : `None` = tous, `Some(liste)` = seulement ceux-là.
    pub fn portee(&self) -> Option<Vec<i64>> {
        if self.role == Role::Admin || !self.restreint {
            None
        } else {
            Some(self.emplacements.clone())
        }
    }

    /// L'utilisateur a-t-il le droit de voir / modifier ce qui se trouve à cet emplacement ?
    /// Un article sans emplacement n'est visible que par ceux qui ont un accès complet.
    pub fn peut_voir(&self, emplacement_id: Option<i64>) -> bool {
        match self.portee() {
            None => true,
            Some(liste) => emplacement_id.is_some_and(|id| liste.contains(&id)),
        }
    }
}

/// Données pour créer / modifier un utilisateur.
#[derive(Debug, Clone, Deserialize)]
pub struct DonneesUtilisateur {
    pub nom: String,
    /// PIN en clair (4 à 8 chiffres) ; optionnel en modification.
    #[serde(default)]
    pub pin: Option<String>,
    pub role: Role,
    /// Limiter l'accès aux emplacements listés (absent = inchangé).
    #[serde(default)]
    pub restreint: Option<bool>,
    /// Emplacements visibles si l'accès est limité (absent = inchangé).
    #[serde(default)]
    pub emplacements: Option<Vec<i64>>,
}

/// Statistiques du tableau de bord.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TableauDeBord {
    pub nb_produits: i64,
    pub quantite_totale: f64,
    pub valeur_stock: f64,
    pub nb_stock_bas: i64,
    pub nb_ruptures: i64,
    pub mouvements_aujourdhui: i64,
    pub alertes: Vec<Produit>,
    pub derniers_mouvements: Vec<Mouvement>,
}
