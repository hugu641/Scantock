//! Catégories, emplacements et réglages.

use std::collections::BTreeMap;

use crate::base::{nettoyer, Base};
use crate::erreur::{Erreur, Resultat};
use crate::modeles::{Categorie, Emplacement, NouvelEmplacement, NouvelleCategorie};

/// Vérifie qu'une couleur est au format `#rrggbb`.
fn couleur_valide(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|x| x.is_ascii_hexdigit())
}

/// Clés de réglages modifiables depuis l'API.
pub const CLES_REGLAGES: &[&str] = &[
    "nom_entreprise",
    "unites",
    "prefixe_code_interne",
    "devise",
    "format_etiquette",
    "logo",
    // « 1 » : suivi des prix d'achat et de la valeur du stock.
    "suivi_prix",
    // Alertes de stock bas.
    "alerte_ntfy",
    "alerte_ntfy_jeton",
    "alerte_emails",
    "smtp_hote",
    "smtp_port",
    "smtp_securite",
    "smtp_utilisateur",
    "smtp_mot_de_passe",
    "smtp_expediteur",
    // Assistant IA (clé personnelle, service compatible OpenAI).
    "ia_url",
    "ia_modele",
    "ia_cle",
    // Consignes maison données à l'IA (vocabulaire, équivalences…).
    "ia_consignes",
    "web_fournisseur",
    // Sites fournisseurs fouillés en premier (une ligne par site, « TP = site » pour un préfixe).
    "web_sources",
    "web_cle",
    // « 0 » : désactive la recherche d'un code-barres inconnu sur Internet.
    "recherche_code",
];

impl Base {
    // ----------------------------------------------------------------- Catégories

    /// Liste des catégories triées par nom.
    pub async fn categories(&self) -> Resultat<Vec<Categorie>> {
        Ok(
            sqlx::query_as::<_, Categorie>("SELECT * FROM categories ORDER BY nom COLLATE NOCASE")
                .fetch_all(&self.pool)
                .await?,
        )
    }

    /// Crée une catégorie.
    pub async fn creer_categorie(&self, d: &NouvelleCategorie) -> Resultat<Categorie> {
        let (nom, couleur) = valider_categorie(d)?;
        let id = sqlx::query("INSERT INTO categories (nom, couleur) VALUES (?, ?)")
            .bind(&nom)
            .bind(&couleur)
            .execute(&self.pool)
            .await
            .map_err(|e| Erreur::depuis_sqlx(e, "Une catégorie porte déjà ce nom"))?
            .last_insert_rowid();
        Ok(Categorie { id, nom, couleur })
    }

    /// Modifie une catégorie.
    pub async fn modifier_categorie(&self, id: i64, d: &NouvelleCategorie) -> Resultat<Categorie> {
        let (nom, couleur) = valider_categorie(d)?;
        let n = sqlx::query("UPDATE categories SET nom = ?, couleur = ? WHERE id = ?")
            .bind(&nom)
            .bind(&couleur)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(|e| Erreur::depuis_sqlx(e, "Une catégorie porte déjà ce nom"))?
            .rows_affected();
        if n == 0 {
            return Err(Erreur::introuvable("Catégorie introuvable"));
        }
        Ok(Categorie { id, nom, couleur })
    }

    /// Supprime une catégorie (les produits perdent simplement leur catégorie).
    pub async fn supprimer_categorie(&self, id: i64) -> Resultat<()> {
        let n = sqlx::query("DELETE FROM categories WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?
            .rows_affected();
        if n == 0 {
            return Err(Erreur::introuvable("Catégorie introuvable"));
        }
        Ok(())
    }

    /// Trouve une catégorie par son nom, ou la crée (import CSV).
    pub(crate) async fn categorie_par_nom_ou_creer(&self, nom: &str) -> Resultat<Option<i64>> {
        let nom = nettoyer(nom);
        if nom.is_empty() {
            return Ok(None);
        }
        if let Some(id) = sqlx::query_scalar::<_, i64>("SELECT id FROM categories WHERE nom = ?")
            .bind(&nom)
            .fetch_optional(&self.pool)
            .await?
        {
            return Ok(Some(id));
        }
        let c = self
            .creer_categorie(&NouvelleCategorie { nom, couleur: None })
            .await?;
        Ok(Some(c.id))
    }

    // --------------------------------------------------------------- Emplacements

    /// Liste des emplacements triés par nom.
    pub async fn emplacements(&self) -> Resultat<Vec<Emplacement>> {
        Ok(sqlx::query_as::<_, Emplacement>(
            "SELECT * FROM emplacements ORDER BY nom COLLATE NOCASE",
        )
        .fetch_all(&self.pool)
        .await?)
    }

    /// Crée un emplacement.
    pub async fn creer_emplacement(&self, d: &NouvelEmplacement) -> Resultat<Emplacement> {
        let (nom, description) = valider_emplacement(d)?;
        let id = sqlx::query("INSERT INTO emplacements (nom, description) VALUES (?, ?)")
            .bind(&nom)
            .bind(&description)
            .execute(&self.pool)
            .await
            .map_err(|e| Erreur::depuis_sqlx(e, "Un emplacement porte déjà ce nom"))?
            .last_insert_rowid();
        Ok(Emplacement {
            id,
            nom,
            description,
        })
    }

    /// Modifie un emplacement.
    pub async fn modifier_emplacement(
        &self,
        id: i64,
        d: &NouvelEmplacement,
    ) -> Resultat<Emplacement> {
        let (nom, description) = valider_emplacement(d)?;
        let n = sqlx::query("UPDATE emplacements SET nom = ?, description = ? WHERE id = ?")
            .bind(&nom)
            .bind(&description)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(|e| Erreur::depuis_sqlx(e, "Un emplacement porte déjà ce nom"))?
            .rows_affected();
        if n == 0 {
            return Err(Erreur::introuvable("Emplacement introuvable"));
        }
        Ok(Emplacement {
            id,
            nom,
            description,
        })
    }

    /// Supprime un emplacement.
    pub async fn supprimer_emplacement(&self, id: i64) -> Resultat<()> {
        let n = sqlx::query("DELETE FROM emplacements WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?
            .rows_affected();
        if n == 0 {
            return Err(Erreur::introuvable("Emplacement introuvable"));
        }
        Ok(())
    }

    /// Trouve un emplacement par son nom, ou le crée (import CSV).
    pub(crate) async fn emplacement_par_nom_ou_creer(&self, nom: &str) -> Resultat<Option<i64>> {
        let nom = nettoyer(nom);
        if nom.is_empty() {
            return Ok(None);
        }
        if let Some(id) = sqlx::query_scalar::<_, i64>("SELECT id FROM emplacements WHERE nom = ?")
            .bind(&nom)
            .fetch_optional(&self.pool)
            .await?
        {
            return Ok(Some(id));
        }
        let e = self
            .creer_emplacement(&NouvelEmplacement {
                nom,
                description: None,
            })
            .await?;
        Ok(Some(e.id))
    }

    // ------------------------------------------------------------------- Réglages

    /// Tous les réglages publics (clé → valeur).
    pub async fn reglages(&self) -> Resultat<BTreeMap<String, String>> {
        let lignes: Vec<(String, String)> = sqlx::query_as("SELECT cle, valeur FROM reglages")
            .fetch_all(&self.pool)
            .await?;
        Ok(lignes
            .into_iter()
            .filter(|(k, _)| CLES_REGLAGES.contains(&k.as_str()))
            .collect())
    }

    /// Lit un réglage.
    pub async fn reglage(&self, cle: &str) -> Resultat<Option<String>> {
        Ok(
            sqlx::query_scalar::<_, String>("SELECT valeur FROM reglages WHERE cle = ?")
                .bind(cle)
                .fetch_optional(&self.pool)
                .await?,
        )
    }

    /// Écrit un réglage (sans contrôle de clé : usage interne).
    pub async fn ecrire_reglage(&self, cle: &str, valeur: &str) -> Resultat<()> {
        sqlx::query(
            "INSERT INTO reglages (cle, valeur) VALUES (?, ?)
             ON CONFLICT(cle) DO UPDATE SET valeur = excluded.valeur",
        )
        .bind(cle)
        .bind(valeur)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Met à jour plusieurs réglages publics après validation.
    pub async fn modifier_reglages(&self, valeurs: &BTreeMap<String, String>) -> Resultat<()> {
        for (cle, valeur) in valeurs {
            if !CLES_REGLAGES.contains(&cle.as_str()) {
                return Err(Erreur::invalide(format!("Réglage inconnu : {cle}")));
            }
            if cle == "unites" {
                let liste: Vec<String> = serde_json::from_str(valeur).map_err(|_| {
                    Erreur::invalide("Les unités doivent être une liste JSON de textes")
                })?;
                if liste.is_empty() || liste.iter().any(|u| nettoyer(u).is_empty()) {
                    return Err(Erreur::invalide(
                        "La liste des unités ne peut pas être vide",
                    ));
                }
            }
            if cle == "alerte_ntfy"
                && !valeur.trim().is_empty()
                && !(valeur.starts_with("https://") || valeur.starts_with("http://"))
            {
                return Err(Erreur::invalide(
                    "L'adresse ntfy doit commencer par https:// (ex : https://ntfy.sh/mon-sujet)",
                ));
            }
            if cle == "web_sources" && valeur.chars().count() > 2000 {
                return Err(Erreur::invalide(
                    "Liste des sources trop longue (2 000 caractères max.)",
                ));
            }
            if cle == "ia_consignes" && valeur.chars().count() > 4000 {
                return Err(Erreur::invalide(
                    "Consignes pour l'IA trop longues (4 000 caractères max.)",
                ));
            }
            if cle == "smtp_port"
                && !valeur.trim().is_empty()
                && valeur.trim().parse::<u16>().is_err()
            {
                return Err(Erreur::invalide("Port SMTP invalide"));
            }
            if cle == "logo" {
                // Le logo est stocké en « data URL » d'image (redimensionnée côté client).
                let ok = valeur.is_empty()
                    || [
                        "data:image/png;base64,",
                        "data:image/jpeg;base64,",
                        "data:image/webp;base64,",
                    ]
                    .iter()
                    .any(|p| valeur.starts_with(p));
                if !ok {
                    return Err(Erreur::invalide(
                        "Logo invalide (PNG, JPEG ou WebP attendu)",
                    ));
                }
                if valeur.len() > 600_000 {
                    return Err(Erreur::invalide("Logo trop volumineux"));
                }
            } else if valeur.len() > 20_000 {
                return Err(Erreur::invalide("Valeur de réglage trop longue"));
            }
        }
        for (cle, valeur) in valeurs {
            self.ecrire_reglage(cle, &nettoyer(valeur)).await?;
        }
        Ok(())
    }

    /// Réserve et renvoie le prochain code interne (ex : `STK-000042`).
    pub async fn prochain_code_interne(&self) -> Resultat<String> {
        let mut tx = self.pool.begin().await?;
        let prefixe: String =
            sqlx::query_scalar("SELECT valeur FROM reglages WHERE cle = 'prefixe_code_interne'")
                .fetch_optional(&mut *tx)
                .await?
                .unwrap_or_else(|| "STK-".to_string());
        let mut n: i64 =
            sqlx::query_scalar("SELECT valeur FROM reglages WHERE cle = 'prochain_code_interne'")
                .fetch_optional(&mut *tx)
                .await?
                .and_then(|v: String| v.parse().ok())
                .unwrap_or(1);
        // On saute les codes déjà pris (ex : saisis à la main).
        let code = loop {
            let candidat = format!("{prefixe}{n:06}");
            let pris: Option<i64> =
                sqlx::query_scalar("SELECT id FROM codes_produit WHERE code = ?")
                    .bind(&candidat)
                    .fetch_optional(&mut *tx)
                    .await?;
            n += 1;
            if pris.is_none() {
                break candidat;
            }
        };
        sqlx::query(
            "INSERT INTO reglages (cle, valeur) VALUES ('prochain_code_interne', ?)
             ON CONFLICT(cle) DO UPDATE SET valeur = excluded.valeur",
        )
        .bind(n.to_string())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(code)
    }
}

fn valider_categorie(d: &NouvelleCategorie) -> Resultat<(String, String)> {
    let nom = nettoyer(&d.nom);
    if nom.is_empty() {
        return Err(Erreur::invalide("Le nom de la catégorie est obligatoire"));
    }
    if nom.chars().count() > 100 {
        return Err(Erreur::invalide(
            "Nom de catégorie trop long (100 caractères max.)",
        ));
    }
    let couleur = d
        .couleur
        .as_deref()
        .map(nettoyer)
        .filter(|c| !c.is_empty())
        .unwrap_or_else(|| "#64748b".to_string());
    if !couleur_valide(&couleur) {
        return Err(Erreur::invalide(
            "Couleur invalide (format attendu : #rrggbb)",
        ));
    }
    Ok((nom, couleur.to_lowercase()))
}

fn valider_emplacement(d: &NouvelEmplacement) -> Resultat<(String, String)> {
    let nom = nettoyer(&d.nom);
    if nom.is_empty() {
        return Err(Erreur::invalide("Le nom de l'emplacement est obligatoire"));
    }
    if nom.chars().count() > 100 {
        return Err(Erreur::invalide(
            "Nom d'emplacement trop long (100 caractères max.)",
        ));
    }
    let description = d.description.as_deref().map(nettoyer).unwrap_or_default();
    Ok((nom, description))
}
