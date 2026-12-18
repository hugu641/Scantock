//! # scantock-core
//!
//! Cœur métier de Scantock, partagé entre le serveur autonome et l'application
//! Tauri : modèles, base SQLite (migrations intégrées) et logique de stock.

pub mod abonnements;
pub mod base;
pub mod classeur;
pub mod documents;
pub mod echanges;
pub mod erreur;
pub mod import_fichier;
pub mod modeles;
pub mod mouvements;
pub mod postes;
pub mod previsions;
pub mod produits;
pub mod referentiels;
pub mod utilisateurs;

pub use base::Base;
pub use erreur::{Erreur, Resultat};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_import;
