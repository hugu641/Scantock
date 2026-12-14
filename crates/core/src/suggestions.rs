//! Suggestions : idées d'ajouts, améliorations et problèmes envoyés depuis
//! l'application, pour le développeur de Scantock.
//!
//! Chacun peut en proposer ; l'administrateur les retrouve dans Réglages, les
//! transmet au développeur (ticket GitHub pré-rempli) et suit leur avancement.

use serde::Serialize;

use crate::base::{maintenant, nettoyer, Base};
use crate::erreur::{Erreur, Resultat};

/// Nombre maximal de suggestions conservées.
const SUGGESTIONS_MAX: i64 = 2000;

pub const GENRES: [&str; 3] = ["idee", "amelioration", "probleme"];
pub const STATUTS: [&str; 4] = ["nouvelle", "envoyee", "faite", "refusee"];

/// Une suggestion.
#[derive(Debug, Clone, Serialize)]
pub struct Suggestion {
    pub id: i64,
    pub genre: String,
    pub titre: String,
    pub description: String,
    pub auteur_id: Option<i64>,
    pub auteur: String,
    pub statut: String,
    pub cree_le: String,
}

type Ligne = (
    i64,
    String,
    String,
    String,
    Option<i64>,
    String,
    String,
    String,
);

fn depuis_ligne(
    (id, genre, titre, description, auteur_id, auteur, statut, cree_le): Ligne,
) -> Suggestion {
    Suggestion {
        id,
        genre,
        titre,
        description,
        auteur_id,
        auteur,
        statut,
        cree_le,
    }
}

const SELECT: &str =
    "SELECT id, genre, titre, description, auteur_id, auteur, statut, cree_le FROM suggestions";

impl Base {
    /// Suggestions, les plus récentes d'abord (toutes, ou celles d'un auteur).
    pub async fn suggestions(&self, auteur_id: Option<i64>) -> Resultat<Vec<Suggestion>> {
        let lignes: Vec<Ligne> = match auteur_id {
            Some(a) => {
                sqlx::query_as(&format!("{SELECT} WHERE auteur_id = ? ORDER BY id DESC"))
                    .bind(a)
                    .fetch_all(&self.pool)
                    .await?
            }
            None => {
                sqlx::query_as(&format!("{SELECT} ORDER BY id DESC"))
                    .fetch_all(&self.pool)
                    .await?
            }
        };
        Ok(lignes.into_iter().map(depuis_ligne).collect())
    }

    /// Une suggestion par identifiant.
    pub async fn suggestion(&self, id: i64) -> Resultat<Suggestion> {
        let ligne: Option<Ligne> = sqlx::query_as(&format!("{SELECT} WHERE id = ?"))
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;
        ligne
            .map(depuis_ligne)
            .ok_or_else(|| Erreur::introuvable("Suggestion introuvable"))
    }

    /// Enregistre une nouvelle suggestion.
    pub async fn creer_suggestion(
        &self,
        genre: &str,
        titre: &str,
        description: &str,
        auteur_id: i64,
    ) -> Resultat<Suggestion> {
        if !GENRES.contains(&genre) {
            return Err(Erreur::invalide("Type de suggestion inconnu"));
        }
        let titre = nettoyer(titre).replace('\n', " ");
        if titre.is_empty() {
            return Err(Erreur::invalide("Donnez un titre à votre suggestion"));
        }
        if titre.chars().count() > 120 {
            return Err(Erreur::invalide("Titre trop long (120 caractères au plus)"));
        }
        let description = nettoyer(description);
        if description.chars().count() > 5000 {
            return Err(Erreur::invalide(
                "Description trop longue (5000 caractères au plus)",
            ));
        }
        let nombre: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM suggestions")
            .fetch_one(&self.pool)
            .await?;
        if nombre >= SUGGESTIONS_MAX {
            return Err(Erreur::invalide(
                "Trop de suggestions enregistrées : l'administrateur doit en supprimer",
            ));
        }
        let auteur = self.utilisateur(auteur_id).await?;
        let id = sqlx::query(
            "INSERT INTO suggestions (genre, titre, description, auteur_id, auteur, cree_le)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(genre)
        .bind(&titre)
        .bind(&description)
        .bind(auteur_id)
        .bind(&auteur.nom)
        .bind(maintenant())
        .execute(&self.pool)
        .await?
        .last_insert_rowid();
        self.suggestion(id).await
    }

    /// Change l'avancement d'une suggestion.
    pub async fn statut_suggestion(&self, id: i64, statut: &str) -> Resultat<Suggestion> {
        if !STATUTS.contains(&statut) {
            return Err(Erreur::invalide("Statut inconnu"));
        }
        let n = sqlx::query("UPDATE suggestions SET statut = ? WHERE id = ?")
            .bind(statut)
            .bind(id)
            .execute(&self.pool)
            .await?
            .rows_affected();
        if n == 0 {
            return Err(Erreur::introuvable("Suggestion introuvable"));
        }
        self.suggestion(id).await
    }

    /// Supprime une suggestion.
    pub async fn supprimer_suggestion(&self, id: i64) -> Resultat<()> {
        sqlx::query("DELETE FROM suggestions WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}
