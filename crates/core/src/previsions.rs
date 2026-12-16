//! Prévisions de consommation : à partir des sorties des 30 derniers jours, estime
//! pour chaque article combien de jours il tiendra et ce qu'il faudrait racheter.

use std::collections::HashMap;

use serde::Serialize;

use crate::base::Base;
use crate::erreur::Resultat;
use crate::modeles::FiltreProduits;

/// Fenêtre d'observation (jours).
const FENETRE_JOURS: f64 = 30.0;
/// Couverture visée pour la quantité conseillée (jours).
const COUVERTURE_JOURS: f64 = 30.0;

/// Niveau d'urgence d'un article.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Niveau {
    Rupture,
    /// Moins d'une semaine de stock au rythme actuel.
    Urgent,
    /// Moins de deux semaines de stock, ou sous le seuil d'alerte.
    Bientot,
    Ok,
}

#[derive(Debug, Clone, Serialize)]
pub struct Prevision {
    pub produit_id: i64,
    pub nom: String,
    pub unite: String,
    pub emplacement_nom: Option<String>,
    pub quantite: f64,
    pub seuil_min: f64,
    /// Total des sorties sur la fenêtre d'observation.
    pub sorties: f64,
    /// Consommation moyenne par jour.
    pub par_jour: f64,
    /// Jours de stock restants au rythme actuel (`None` si aucune sortie récente).
    pub jours_restants: Option<f64>,
    /// Quantité à racheter pour couvrir 30 jours (0 si inutile).
    pub a_racheter: f64,
    pub niveau: Niveau,
}

fn arrondi(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

impl Base {
    /// Prévisions de tous les articles qui ont bougé ou qui sont à surveiller,
    /// du plus urgent au moins urgent. `portee` limite aux emplacements autorisés.
    pub async fn previsions(&self, portee: Option<Vec<i64>>) -> Resultat<Vec<Prevision>> {
        let maintenant = chrono::Utc::now();
        let depuis = (maintenant - chrono::Duration::days(FENETRE_JOURS as i64))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        // Historique plus court que la fenêtre : on divise par son âge réel (au moins 7 jours),
        // sinon la consommation serait sous-estimée.
        let premiere: Option<String> = sqlx::query_scalar("SELECT MIN(date) FROM mouvements")
            .fetch_one(&self.pool)
            .await?;
        let age = premiere
            .and_then(|d| chrono::DateTime::parse_from_rfc3339(&d).ok())
            .map(|d| (maintenant - d.with_timezone(&chrono::Utc)).num_hours() as f64 / 24.0)
            .unwrap_or(FENETRE_JOURS);
        let jours = age.clamp(7.0, FENETRE_JOURS);

        let sorties: Vec<(i64, f64)> = sqlx::query_as(
            "SELECT produit_id, SUM(quantite) FROM mouvements \
             WHERE type = 'sortie' AND produit_id IS NOT NULL AND date >= ? GROUP BY produit_id",
        )
        .bind(depuis)
        .fetch_all(&self.pool)
        .await?;
        let sorties: HashMap<i64, f64> = sorties.into_iter().collect();

        let produits = self
            .produits(&FiltreProduits {
                portee,
                ..Default::default()
            })
            .await?;
        let mut liste = Vec::new();
        for p in produits {
            let total = sorties.get(&p.id).copied().unwrap_or(0.0);
            let par_jour = total / jours;
            let jours_restants = (par_jour > 0.0).then(|| p.quantite.max(0.0) / par_jour);
            let sous_seuil = p.seuil_min > 0.0 && p.quantite <= p.seuil_min;
            let niveau = if p.quantite <= 0.0 && (total > 0.0 || p.seuil_min > 0.0) {
                Niveau::Rupture
            } else if jours_restants.is_some_and(|j| j <= 7.0) {
                Niveau::Urgent
            } else if sous_seuil || jours_restants.is_some_and(|j| j <= 14.0) {
                Niveau::Bientot
            } else {
                Niveau::Ok
            };
            // Les articles sans mouvement ni alerte ne sont pas intéressants.
            if total <= 0.0 && niveau == Niveau::Ok {
                continue;
            }
            let besoin = par_jour * COUVERTURE_JOURS - p.quantite;
            liste.push(Prevision {
                produit_id: p.id,
                nom: p.nom,
                unite: p.unite,
                emplacement_nom: p.emplacement_nom,
                quantite: arrondi(p.quantite),
                seuil_min: p.seuil_min,
                sorties: arrondi(total),
                par_jour: arrondi(par_jour),
                jours_restants: jours_restants.map(arrondi),
                a_racheter: if besoin > 0.0 { besoin.ceil() } else { 0.0 },
                niveau,
            });
        }
        liste.sort_by(|a, b| {
            a.niveau
                .cmp(&b.niveau)
                .then(
                    a.jours_restants
                        .unwrap_or(f64::MAX)
                        .total_cmp(&b.jours_restants.unwrap_or(f64::MAX)),
                )
                .then(a.nom.to_lowercase().cmp(&b.nom.to_lowercase()))
        });
        Ok(liste)
    }
}
