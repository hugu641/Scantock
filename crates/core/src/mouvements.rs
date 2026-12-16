//! Mouvements de stock : entrées, sorties, inventaires et transferts.
//!
//! Chaque mouvement est appliqué dans une transaction : la mise à jour de la
//! quantité et l'écriture dans l'historique sont indissociables. Une sortie ne
//! peut jamais rendre le stock négatif.

use serde::Serialize;
use sqlx::{QueryBuilder, Sqlite, SqliteConnection};

use crate::base::{maintenant, nettoyer, Base};
use crate::erreur::{Erreur, Resultat};
use crate::modeles::{
    DemandeMouvement, FiltreMouvements, Mouvement, Produit, TableauDeBord, TypeMouvement,
    Utilisateur,
};
use crate::produits::{arrondir, verifier_nombre};

/// Tolérance pour les comparaisons de quantités décimales.
const EPSILON: f64 = 1e-9;

/// Ligne d'historique à insérer.
pub(crate) struct NouvelleLigne<'a> {
    pub produit_id: i64,
    pub produit_nom: &'a str,
    pub produit_code: &'a str,
    pub type_mouvement: TypeMouvement,
    pub quantite: f64,
    pub stock_avant: f64,
    pub stock_apres: f64,
    pub emplacement_source: Option<&'a str>,
    pub emplacement_dest: Option<&'a str>,
    pub auteur: Option<&'a Utilisateur>,
    pub note: &'a str,
    pub date: &'a str,
}

/// Insère une ligne dans l'historique (au sein d'une transaction existante).
pub(crate) async fn inserer_mouvement(
    conn: &mut SqliteConnection,
    l: NouvelleLigne<'_>,
) -> Resultat<i64> {
    let id = sqlx::query(
        "INSERT INTO mouvements (produit_id, produit_nom, produit_code, type, quantite, \
         stock_avant, stock_apres, emplacement_source, emplacement_dest, utilisateur_id, \
         utilisateur_nom, note, date) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(l.produit_id)
    .bind(l.produit_nom)
    .bind(l.produit_code)
    .bind(l.type_mouvement.as_str())
    .bind(l.quantite)
    .bind(l.stock_avant)
    .bind(l.stock_apres)
    .bind(l.emplacement_source)
    .bind(l.emplacement_dest)
    .bind(l.auteur.map(|u| u.id))
    .bind(l.auteur.map(|u| u.nom.as_str()).unwrap_or(""))
    .bind(l.note)
    .bind(l.date)
    .execute(&mut *conn)
    .await?
    .last_insert_rowid();
    Ok(id)
}

/// Page de résultats de l'historique.
#[derive(Debug, Clone, Serialize)]
pub struct PageMouvements {
    pub total: i64,
    pub mouvements: Vec<Mouvement>,
}

/// Ajoute les conditions de filtre à une requête sur `mouvements`.
fn filtrer(qb: &mut QueryBuilder<'_, Sqlite>, f: &FiltreMouvements) {
    qb.push(" WHERE 1 = 1");
    if let Some(id) = f.produit_id {
        qb.push(" AND produit_id = ").push_bind(id);
    }
    if let Some(id) = f.utilisateur_id {
        qb.push(" AND utilisateur_id = ").push_bind(id);
    }
    if let Some(t) = f.type_mouvement.as_deref().filter(|t| !t.is_empty()) {
        qb.push(" AND type = ").push_bind(t.to_string());
    }
    if let Some(d) = f.depuis.as_deref().filter(|d| !d.is_empty()) {
        qb.push(" AND date >= ").push_bind(d.to_string());
    }
    if let Some(d) = f.jusqua.as_deref().filter(|d| !d.is_empty()) {
        // Date seule : on inclut toute la journée.
        let borne = if d.len() == 10 {
            format!("{d}T23:59:59.999Z")
        } else {
            d.to_string()
        };
        qb.push(" AND date <= ").push_bind(borne);
    }
    if let Some(portee) = &f.portee {
        // Seuls les mouvements d'articles rangés dans les emplacements autorisés.
        qb.push(" AND produit_id IN (SELECT id FROM produits WHERE 1 = 1");
        crate::produits::clause_portee(qb, "emplacement_id", portee);
        qb.push(")");
    }
    if let Some(q) = f.q.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
        let motif = format!("%{}%", q.replace(['%', '_'], ""));
        qb.push(" AND (produit_nom LIKE ")
            .push_bind(motif.clone())
            .push(" OR produit_code LIKE ")
            .push_bind(motif.clone())
            .push(" OR note LIKE ")
            .push_bind(motif.clone())
            .push(" OR utilisateur_nom LIKE ")
            .push_bind(motif)
            .push(")");
    }
}

impl Base {
    /// Applique un mouvement de stock sur un produit.
    ///
    /// Renvoie le mouvement enregistré et le produit à jour.
    pub async fn enregistrer_mouvement(
        &self,
        produit_id: i64,
        demande: &DemandeMouvement,
        auteur: Option<&Utilisateur>,
    ) -> Resultat<(Mouvement, Produit)> {
        let note = nettoyer(demande.note.as_deref().unwrap_or(""));
        if note.chars().count() > 500 {
            return Err(Erreur::invalide("Note trop longue (500 caractères max.)"));
        }
        let q = verifier_nombre(demande.quantite, "La quantité")?;
        match demande.type_mouvement {
            TypeMouvement::Entree | TypeMouvement::Sortie if q <= 0.0 => {
                return Err(Erreur::invalide("La quantité doit être supérieure à zéro"));
            }
            _ => {}
        }
        let date = maintenant();
        let mut tx = self.pool.begin().await?;

        // On commence par une écriture pour prendre immédiatement le verrou
        // d'écriture SQLite : deux appareils simultanés sont ainsi sérialisés.
        let touche = sqlx::query("UPDATE produits SET modifie_le = ? WHERE id = ?")
            .bind(&date)
            .bind(produit_id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if touche == 0 {
            return Err(Erreur::introuvable("Produit introuvable"));
        }
        let (nom, code, unite, avant, empl_id, empl_nom): (
            String,
            String,
            String,
            f64,
            Option<i64>,
            Option<String>,
        ) = sqlx::query_as(
            "SELECT p.nom, p.code, p.unite, p.quantite, p.emplacement_id, e.nom \
             FROM produits p LEFT JOIN emplacements e ON e.id = p.emplacement_id WHERE p.id = ?",
        )
        .bind(produit_id)
        .fetch_one(&mut *tx)
        .await?;

        let mut empl_source = None;
        let mut empl_dest = None;
        let (quantite, apres) = match demande.type_mouvement {
            TypeMouvement::Entree => (q, arrondir(avant + q)),
            TypeMouvement::Sortie => {
                if q > avant + EPSILON {
                    return Err(Erreur::StockInsuffisant {
                        disponible: avant,
                        demande: q,
                        unite,
                    });
                }
                (q, arrondir((avant - q).max(0.0)))
            }
            TypeMouvement::Inventaire => (q, arrondir(q)),
            TypeMouvement::Transfert => {
                let dest_id = demande
                    .emplacement_id
                    .ok_or_else(|| Erreur::invalide("Choisissez l'emplacement de destination"))?;
                if Some(dest_id) == empl_id {
                    return Err(Erreur::invalide(
                        "Le produit se trouve déjà à cet emplacement",
                    ));
                }
                let dest: Option<String> =
                    sqlx::query_scalar("SELECT nom FROM emplacements WHERE id = ?")
                        .bind(dest_id)
                        .fetch_optional(&mut *tx)
                        .await?;
                let dest = dest.ok_or_else(|| Erreur::invalide("Emplacement inexistant"))?;
                sqlx::query("UPDATE produits SET emplacement_id = ? WHERE id = ?")
                    .bind(dest_id)
                    .bind(produit_id)
                    .execute(&mut *tx)
                    .await?;
                empl_source = empl_nom.clone();
                empl_dest = Some(dest);
                (avant, avant)
            }
        };
        if apres < 0.0 {
            // Garde-fou : ne devrait jamais arriver grâce aux contrôles ci-dessus.
            return Err(Erreur::StockInsuffisant {
                disponible: avant,
                demande: q,
                unite,
            });
        }
        sqlx::query("UPDATE produits SET quantite = ? WHERE id = ?")
            .bind(apres)
            .bind(produit_id)
            .execute(&mut *tx)
            .await?;
        let mouvement_id = inserer_mouvement(
            &mut tx,
            NouvelleLigne {
                produit_id,
                produit_nom: &nom,
                produit_code: &code,
                type_mouvement: demande.type_mouvement,
                quantite,
                stock_avant: avant,
                stock_apres: apres,
                emplacement_source: empl_source.as_deref(),
                emplacement_dest: empl_dest.as_deref(),
                auteur,
                note: &note,
                date: &date,
            },
        )
        .await?;
        tx.commit().await?;

        let mouvement = self.mouvement(mouvement_id).await?;
        let produit = self.produit(produit_id).await?;
        Ok((mouvement, produit))
    }

    /// Un mouvement par identifiant.
    pub async fn mouvement(&self, id: i64) -> Resultat<Mouvement> {
        sqlx::query_as::<_, Mouvement>("SELECT * FROM mouvements WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?
            .ok_or_else(|| Erreur::introuvable("Mouvement introuvable"))
    }

    /// Historique filtré, du plus récent au plus ancien.
    pub async fn mouvements(&self, f: &FiltreMouvements) -> Resultat<PageMouvements> {
        let mut qc: QueryBuilder<Sqlite> = QueryBuilder::new("SELECT COUNT(*) FROM mouvements");
        filtrer(&mut qc, f);
        let total: i64 = qc.build_query_scalar().fetch_one(&self.pool).await?;

        let limite = f.limite.unwrap_or(100).clamp(1, 10_000);
        let decalage = f.decalage.unwrap_or(0).max(0);
        let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new("SELECT * FROM mouvements");
        filtrer(&mut qb, f);
        qb.push(" ORDER BY date DESC, id DESC LIMIT ")
            .push_bind(limite)
            .push(" OFFSET ")
            .push_bind(decalage);
        let mouvements = qb.build_query_as().fetch_all(&self.pool).await?;
        Ok(PageMouvements { total, mouvements })
    }

    /// Statistiques pour le tableau de bord.
    pub async fn tableau_de_bord(&self) -> Resultat<TableauDeBord> {
        self.tableau_de_bord_pour(None).await
    }

    /// Statistiques limitées aux emplacements autorisés (`None` = tout).
    pub async fn tableau_de_bord_pour(&self, portee: Option<Vec<i64>>) -> Resultat<TableauDeBord> {
        let compter = |complement: &'static str| {
            let portee = portee.clone();
            async move {
                let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(format!(
                    "SELECT COUNT(*), COALESCE(SUM(quantite), 0.0), \
                     COALESCE(SUM(quantite * COALESCE(prix_achat, 0)), 0.0) \
                     FROM produits WHERE 1 = 1{complement}"
                ));
                if let Some(p) = &portee {
                    crate::produits::clause_portee(&mut qb, "emplacement_id", p);
                }
                let r: (i64, f64, f64) = qb.build_query_as().fetch_one(&self.pool).await?;
                Ok::<_, Erreur>(r)
            }
        };
        let (nb_produits, quantite_totale, valeur_stock) = compter("").await?;
        let nb_stock_bas = compter(" AND seuil_min > 0 AND quantite <= seuil_min")
            .await?
            .0;
        let nb_ruptures = compter(" AND quantite <= 0").await?.0;
        let aujourdhui = chrono::Utc::now().format("%Y-%m-%d").to_string();
        let mut qm: QueryBuilder<Sqlite> =
            QueryBuilder::new("SELECT COUNT(*) FROM mouvements WHERE date >= ");
        qm.push_bind(aujourdhui);
        if let Some(p) = &portee {
            qm.push(" AND produit_id IN (SELECT id FROM produits WHERE 1 = 1");
            crate::produits::clause_portee(&mut qm, "emplacement_id", p);
            qm.push(")");
        }
        let mouvements_aujourdhui: i64 = qm.build_query_scalar().fetch_one(&self.pool).await?;
        let mut alertes = self
            .produits(&crate::modeles::FiltreProduits {
                stock_bas: Some(true),
                tri: Some("quantite".into()),
                portee: portee.clone(),
                ..Default::default()
            })
            .await?;
        alertes.truncate(20);
        let derniers_mouvements = self
            .mouvements(&FiltreMouvements {
                limite: Some(10),
                portee: portee.clone(),
                ..Default::default()
            })
            .await?
            .mouvements;
        Ok(TableauDeBord {
            nb_produits,
            quantite_totale: arrondir(quantite_totale),
            valeur_stock: (valeur_stock * 100.0).round() / 100.0,
            nb_stock_bas,
            nb_ruptures,
            mouvements_aujourdhui,
            alertes,
            derniers_mouvements,
        })
    }
}
