//! Gestion des produits, de leurs codes et champs personnalisés.

use std::collections::HashMap;

use sqlx::{QueryBuilder, Sqlite, SqliteConnection};

use crate::base::{maintenant, nettoyer, nettoyer_code, Base};
use crate::erreur::{Erreur, Resultat};
use crate::modeles::{
    Champ, DonneesProduit, FiltreProduits, LigneProduit, Produit, TypeMouvement, Utilisateur,
};

/// Requête de base : produit + noms de catégorie / emplacement.
const SELECT_PRODUIT: &str = "SELECT p.id, p.code, p.nom, p.description, p.categorie_id, \
     p.emplacement_id, p.unite, p.quantite, p.seuil_min, p.prix_achat, p.photo, p.cree_le, \
     p.modifie_le, c.nom AS categorie_nom, c.couleur AS categorie_couleur, \
     e.nom AS emplacement_nom \
     FROM produits p \
     LEFT JOIN categories c ON c.id = p.categorie_id \
     LEFT JOIN emplacements e ON e.id = p.emplacement_id";

/// Longueur maximale d'un code-barres accepté.
const LONGUEUR_MAX_CODE: usize = 200;

/// Vérifie qu'une quantité est un nombre fini positif ou nul.
pub(crate) fn verifier_nombre(v: f64, champ: &str) -> Resultat<f64> {
    if !v.is_finite() || v < 0.0 {
        return Err(Erreur::invalide(format!(
            "{champ} doit être un nombre positif ou nul"
        )));
    }
    if v > 1e12 {
        return Err(Erreur::invalide(format!("{champ} est trop grand")));
    }
    Ok(v)
}

/// Arrondit à 6 décimales pour éviter les erreurs d'arrondi des flottants (0,1 + 0,2...).
pub(crate) fn arrondir(v: f64) -> f64 {
    (v * 1_000_000.0).round() / 1_000_000.0
}

/// Échappe `%`, `_` et `\` pour une recherche LIKE.
fn motif_like(q: &str) -> String {
    let mut s = String::with_capacity(q.len() + 2);
    s.push('%');
    for c in q.chars() {
        if matches!(c, '%' | '_' | '\\') {
            s.push('\\');
        }
        s.push(c);
    }
    s.push('%');
    s
}

/// Assemble un produit complet à partir de sa ligne et des tables liées.
fn assembler(l: LigneProduit, codes: Vec<String>, champs: Vec<Champ>) -> Produit {
    let stock_bas = l.seuil_min > 0.0 && l.quantite <= l.seuil_min;
    Produit {
        id: l.id,
        code: l.code,
        codes,
        nom: l.nom,
        description: l.description,
        categorie_id: l.categorie_id,
        categorie_nom: l.categorie_nom,
        categorie_couleur: l.categorie_couleur,
        emplacement_id: l.emplacement_id,
        emplacement_nom: l.emplacement_nom,
        unite: l.unite,
        quantite: l.quantite,
        seuil_min: l.seuil_min,
        prix_achat: l.prix_achat,
        photo: l.photo,
        champs,
        stock_bas,
        cree_le: l.cree_le,
        modifie_le: l.modifie_le,
    }
}

/// Données de produit validées et nettoyées.
struct ProduitValide {
    code: Option<String>,
    codes_secondaires: Option<Vec<String>>,
    nom: String,
    description: String,
    categorie_id: Option<i64>,
    emplacement_id: Option<i64>,
    unite: String,
    quantite: f64,
    seuil_min: f64,
    prix_achat: Option<f64>,
    champs: Option<Vec<Champ>>,
}

fn valider(d: &DonneesProduit) -> Resultat<ProduitValide> {
    let nom = nettoyer(&d.nom);
    if nom.is_empty() {
        return Err(Erreur::invalide("Le nom du produit est obligatoire"));
    }
    if nom.chars().count() > 200 {
        return Err(Erreur::invalide("Nom trop long (200 caractères max.)"));
    }
    let code = d
        .code
        .as_deref()
        .map(nettoyer_code)
        .filter(|c| !c.is_empty());
    if let Some(c) = &code {
        if c.chars().count() > LONGUEUR_MAX_CODE {
            return Err(Erreur::invalide("Code trop long (200 caractères max.)"));
        }
    }
    let codes_secondaires = match &d.codes_secondaires {
        None => None,
        Some(liste) => {
            let mut v: Vec<String> = Vec::new();
            for c in liste.iter().map(|c| nettoyer_code(c)) {
                if c.is_empty() || v.contains(&c) || Some(&c) == code.as_ref() {
                    continue;
                }
                if c.chars().count() > LONGUEUR_MAX_CODE {
                    return Err(Erreur::invalide("Code trop long (200 caractères max.)"));
                }
                v.push(c);
            }
            Some(v)
        }
    };
    let unite = d
        .unite
        .as_deref()
        .map(nettoyer)
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| "pièce".to_string());
    if unite.chars().count() > 20 {
        return Err(Erreur::invalide("Unité trop longue (20 caractères max.)"));
    }
    let champs = match &d.champs {
        None => None,
        Some(liste) => {
            let mut v: Vec<Champ> = Vec::new();
            for ch in liste {
                let cle = nettoyer(&ch.cle);
                if cle.is_empty() {
                    continue;
                }
                if cle.chars().count() > 100 || ch.valeur.chars().count() > 2000 {
                    return Err(Erreur::invalide("Champ personnalisé trop long"));
                }
                if v.iter().any(|x| x.cle.eq_ignore_ascii_case(&cle)) {
                    return Err(Erreur::invalide(format!(
                        "Le champ personnalisé « {cle} » est en double"
                    )));
                }
                v.push(Champ {
                    cle,
                    valeur: nettoyer(&ch.valeur),
                });
            }
            Some(v)
        }
    };
    Ok(ProduitValide {
        code,
        codes_secondaires,
        nom,
        description: d.description.as_deref().map(nettoyer).unwrap_or_default(),
        categorie_id: d.categorie_id,
        emplacement_id: d.emplacement_id,
        unite,
        quantite: arrondir(verifier_nombre(d.quantite.unwrap_or(0.0), "La quantité")?),
        seuil_min: verifier_nombre(d.seuil_min.unwrap_or(0.0), "Le seuil minimum")?,
        prix_achat: match d.prix_achat {
            Some(p) => Some(verifier_nombre(p, "Le prix d'achat")?),
            None => None,
        },
        champs,
    })
}

/// Vérifie que les codes ne sont pas utilisés par un autre produit.
async fn verifier_codes_libres(
    conn: &mut SqliteConnection,
    codes: &[String],
    produit_id: i64,
) -> Resultat<()> {
    for code in codes {
        let autre: Option<String> = sqlx::query_scalar(
            "SELECT p.nom FROM codes_produit cp JOIN produits p ON p.id = cp.produit_id \
             WHERE cp.code = ? AND cp.produit_id <> ?",
        )
        .bind(code)
        .bind(produit_id)
        .fetch_optional(&mut *conn)
        .await?;
        if let Some(nom) = autre {
            return Err(Erreur::conflit(format!(
                "Le code « {code} » est déjà utilisé par le produit « {nom} »"
            )));
        }
    }
    Ok(())
}

/// Vérifie l'existence de la catégorie et de l'emplacement référencés.
async fn verifier_references(
    conn: &mut SqliteConnection,
    categorie_id: Option<i64>,
    emplacement_id: Option<i64>,
) -> Resultat<()> {
    if let Some(id) = categorie_id {
        let ok: Option<i64> = sqlx::query_scalar("SELECT id FROM categories WHERE id = ?")
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?;
        if ok.is_none() {
            return Err(Erreur::invalide("Catégorie inexistante"));
        }
    }
    if let Some(id) = emplacement_id {
        let ok: Option<i64> = sqlx::query_scalar("SELECT id FROM emplacements WHERE id = ?")
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?;
        if ok.is_none() {
            return Err(Erreur::invalide("Emplacement inexistant"));
        }
    }
    Ok(())
}

/// Remplace l'ensemble des codes d'un produit.
/// Article (autre que `sauf_id`) portant le même nom, à la casse, aux accents et
/// aux espaces près : « Vis inox 4x40 » = « vis  INOX 4X40 ».
async fn verifier_nom_libre(conn: &mut SqliteConnection, nom: &str, sauf_id: i64) -> Resultat<()> {
    let cible = crate::import_fichier::normaliser(nom);
    if cible.is_empty() {
        return Ok(());
    }
    let tous: Vec<(i64, String, String)> =
        sqlx::query_as("SELECT id, nom, code FROM produits WHERE id <> ?")
            .bind(sauf_id)
            .fetch_all(&mut *conn)
            .await?;
    if let Some((id, nom, code)) = tous
        .into_iter()
        .find(|(_, n, _)| crate::import_fichier::normaliser(n) == cible)
    {
        return Err(Erreur::NomExistant { id, nom, code });
    }
    Ok(())
}

async fn ecrire_codes(
    conn: &mut SqliteConnection,
    produit_id: i64,
    codes: &[String],
) -> Resultat<()> {
    sqlx::query("DELETE FROM codes_produit WHERE produit_id = ?")
        .bind(produit_id)
        .execute(&mut *conn)
        .await?;
    for code in codes {
        sqlx::query("INSERT INTO codes_produit (produit_id, code) VALUES (?, ?)")
            .bind(produit_id)
            .bind(code)
            .execute(&mut *conn)
            .await
            .map_err(|e| Erreur::depuis_sqlx(e, "Ce code est déjà utilisé par un autre produit"))?;
    }
    Ok(())
}

/// Remplace l'ensemble des champs personnalisés d'un produit.
async fn ecrire_champs(
    conn: &mut SqliteConnection,
    produit_id: i64,
    champs: &[Champ],
) -> Resultat<()> {
    sqlx::query("DELETE FROM champs_produit WHERE produit_id = ?")
        .bind(produit_id)
        .execute(&mut *conn)
        .await?;
    for ch in champs {
        sqlx::query("INSERT INTO champs_produit (produit_id, cle, valeur) VALUES (?, ?, ?)")
            .bind(produit_id)
            .bind(&ch.cle)
            .bind(&ch.valeur)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

/// Ajoute la restriction « seulement ces emplacements » à une requête.
pub(crate) fn clause_portee(qb: &mut QueryBuilder<Sqlite>, colonne: &str, portee: &[i64]) {
    if portee.is_empty() {
        qb.push(" AND 0");
        return;
    }
    qb.push(format!(" AND {colonne} IN ("));
    let mut liste = qb.separated(", ");
    for id in portee {
        liste.push_bind(*id);
    }
    liste.push_unseparated(")");
}

impl Base {
    /// Liste des produits avec filtres et tri.
    pub async fn produits(&self, f: &FiltreProduits) -> Resultat<Vec<Produit>> {
        let mut qb: QueryBuilder<Sqlite> = QueryBuilder::new(SELECT_PRODUIT);
        qb.push(" WHERE 1 = 1");
        if let Some(q) = f.q.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
            let motif = motif_like(q);
            qb.push(" AND (p.nom LIKE ")
                .push_bind(motif.clone())
                .push(" ESCAPE '\\' OR p.description LIKE ")
                .push_bind(motif.clone())
                .push(" ESCAPE '\\' OR EXISTS (SELECT 1 FROM codes_produit cp WHERE cp.produit_id = p.id AND cp.code LIKE ")
                .push_bind(motif)
                .push(" ESCAPE '\\'))");
        }
        if let Some(id) = f.categorie_id {
            qb.push(" AND p.categorie_id = ").push_bind(id);
        }
        if let Some(id) = f.emplacement_id {
            qb.push(" AND p.emplacement_id = ").push_bind(id);
        }
        if f.stock_bas == Some(true) {
            qb.push(" AND p.seuil_min > 0 AND p.quantite <= p.seuil_min");
        }
        if let Some(portee) = &f.portee {
            clause_portee(&mut qb, "p.emplacement_id", portee);
        }
        // Le tri est choisi dans une liste fermée : aucune injection possible.
        let colonne = match f.tri.as_deref() {
            Some("quantite") => "p.quantite",
            Some("modifie_le") => "p.modifie_le",
            Some("code") => "p.code",
            Some("valeur") => "(p.quantite * COALESCE(p.prix_achat, 0))",
            Some("emplacement") => "e.nom",
            _ => "p.nom COLLATE NOCASE",
        };
        let ordre = if f.ordre.as_deref() == Some("desc") {
            "DESC"
        } else {
            "ASC"
        };
        qb.push(format!(" ORDER BY {colonne} {ordre}, p.id ASC"));
        let lignes: Vec<LigneProduit> = qb.build_query_as().fetch_all(&self.pool).await?;
        self.completer(lignes).await
    }

    /// Ajoute codes et champs personnalisés à une liste de lignes.
    async fn completer(&self, lignes: Vec<LigneProduit>) -> Resultat<Vec<Produit>> {
        if lignes.is_empty() {
            return Ok(Vec::new());
        }
        let mut codes: HashMap<i64, Vec<String>> = HashMap::new();
        let mut champs: HashMap<i64, Vec<Champ>> = HashMap::new();
        if lignes.len() == 1 {
            let id = lignes[0].id;
            let c: Vec<(i64, String)> = sqlx::query_as(
                "SELECT produit_id, code FROM codes_produit WHERE produit_id = ? ORDER BY id",
            )
            .bind(id)
            .fetch_all(&self.pool)
            .await?;
            for (pid, code) in c {
                codes.entry(pid).or_default().push(code);
            }
            let ch: Vec<(i64, String, String)> = sqlx::query_as(
                "SELECT produit_id, cle, valeur FROM champs_produit WHERE produit_id = ? ORDER BY id",
            )
            .bind(id)
            .fetch_all(&self.pool)
            .await?;
            for (pid, cle, valeur) in ch {
                champs.entry(pid).or_default().push(Champ { cle, valeur });
            }
        } else {
            let c: Vec<(i64, String)> =
                sqlx::query_as("SELECT produit_id, code FROM codes_produit ORDER BY id")
                    .fetch_all(&self.pool)
                    .await?;
            for (pid, code) in c {
                codes.entry(pid).or_default().push(code);
            }
            let ch: Vec<(i64, String, String)> =
                sqlx::query_as("SELECT produit_id, cle, valeur FROM champs_produit ORDER BY id")
                    .fetch_all(&self.pool)
                    .await?;
            for (pid, cle, valeur) in ch {
                champs.entry(pid).or_default().push(Champ { cle, valeur });
            }
        }
        Ok(lignes
            .into_iter()
            .map(|l| {
                let id = l.id;
                assembler(
                    l,
                    codes.remove(&id).unwrap_or_default(),
                    champs.remove(&id).unwrap_or_default(),
                )
            })
            .collect())
    }

    /// Produit par identifiant.
    pub async fn produit(&self, id: i64) -> Resultat<Produit> {
        let ligne: Option<LigneProduit> =
            sqlx::query_as(&format!("{SELECT_PRODUIT} WHERE p.id = ?"))
                .bind(id)
                .fetch_optional(&self.pool)
                .await?;
        let ligne = ligne.ok_or_else(|| Erreur::introuvable("Produit introuvable"))?;
        self.completer(vec![ligne])
            .await?
            .pop()
            .ok_or_else(|| Erreur::introuvable("Produit introuvable"))
    }

    /// Produit par code (principal ou secondaire). Renvoie `None` si le code est inconnu.
    /// Article portant ce nom (à la casse, aux accents et aux espaces près).
    pub async fn produit_par_nom(&self, nom: &str) -> Resultat<Option<Produit>> {
        let resultat = {
            let mut conn = self.pool.acquire().await?;
            verifier_nom_libre(&mut conn, nom, -1).await
        };
        match resultat {
            Err(Erreur::NomExistant { id, .. }) => Ok(Some(self.produit(id).await?)),
            Err(e) => Err(e),
            Ok(()) => Ok(None),
        }
    }

    pub async fn produit_par_code(&self, code: &str) -> Resultat<Option<Produit>> {
        let code = nettoyer_code(code);
        if code.is_empty() {
            return Ok(None);
        }
        let id: Option<i64> =
            sqlx::query_scalar("SELECT produit_id FROM codes_produit WHERE code = ?")
                .bind(&code)
                .fetch_optional(&self.pool)
                .await?;
        match id {
            Some(id) => Ok(Some(self.produit(id).await?)),
            None => Ok(None),
        }
    }

    /// Crée un produit. Si une quantité initiale est donnée, un mouvement d'entrée est enregistré.
    pub async fn creer_produit(
        &self,
        d: &DonneesProduit,
        auteur: Option<&Utilisateur>,
    ) -> Resultat<Produit> {
        let v = valider(d)?;
        let code = match v.code.clone() {
            Some(c) => c,
            None => self.prochain_code_interne().await?,
        };
        let mut codes = vec![code.clone()];
        for c in v.codes_secondaires.clone().unwrap_or_default() {
            if !codes.contains(&c) {
                codes.push(c);
            }
        }
        let date = maintenant();
        let mut tx = self.pool.begin().await?;
        verifier_references(&mut tx, v.categorie_id, v.emplacement_id).await?;
        verifier_codes_libres(&mut tx, &codes, -1).await?;
        verifier_nom_libre(&mut tx, &v.nom, -1).await?;
        let id = sqlx::query(
            "INSERT INTO produits (code, nom, description, categorie_id, emplacement_id, unite, \
             quantite, seuil_min, prix_achat, cree_le, modifie_le) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&code)
        .bind(&v.nom)
        .bind(&v.description)
        .bind(v.categorie_id)
        .bind(v.emplacement_id)
        .bind(&v.unite)
        .bind(v.quantite)
        .bind(v.seuil_min)
        .bind(v.prix_achat)
        .bind(&date)
        .bind(&date)
        .execute(&mut *tx)
        .await
        .map_err(|e| Erreur::depuis_sqlx(e, "Ce code est déjà utilisé par un autre produit"))?
        .last_insert_rowid();
        ecrire_codes(&mut tx, id, &codes).await?;
        if let Some(champs) = &v.champs {
            ecrire_champs(&mut tx, id, champs).await?;
        }
        if v.quantite > 0.0 {
            crate::mouvements::inserer_mouvement(
                &mut tx,
                crate::mouvements::NouvelleLigne {
                    produit_id: id,
                    produit_nom: &v.nom,
                    produit_code: &code,
                    type_mouvement: TypeMouvement::Entree,
                    quantite: v.quantite,
                    stock_avant: 0.0,
                    stock_apres: v.quantite,
                    emplacement_source: None,
                    emplacement_dest: None,
                    auteur,
                    note: "Stock initial",
                    date: &date,
                },
            )
            .await?;
        }
        tx.commit().await?;
        self.produit(id).await
    }

    /// Modifie un produit. La quantité n'est pas modifiable ici : utiliser les mouvements.
    /// Ajoute un code (code-barres d'un autre conditionnement, d'un autre fournisseur…)
    /// à un article existant, au lieu de créer un doublon.
    pub async fn ajouter_code(&self, id: i64, code: &str) -> Resultat<Produit> {
        let code = crate::base::nettoyer_code(code);
        if code.is_empty() {
            return Err(Erreur::invalide("Code vide"));
        }
        let p = self.produit(id).await?;
        if p.codes.contains(&code) {
            return Ok(p);
        }
        let mut tx = self.pool.begin().await?;
        verifier_codes_libres(&mut tx, std::slice::from_ref(&code), id).await?;
        sqlx::query("INSERT INTO codes_produit (produit_id, code) VALUES (?, ?)")
            .bind(id)
            .bind(&code)
            .execute(&mut *tx)
            .await
            .map_err(|e| Erreur::depuis_sqlx(e, "Ce code est déjà utilisé par un autre produit"))?;
        sqlx::query("UPDATE produits SET modifie_le = ? WHERE id = ?")
            .bind(maintenant())
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        self.produit(id).await
    }

    pub async fn modifier_produit(&self, id: i64, d: &DonneesProduit) -> Resultat<Produit> {
        let v = valider(d)?;
        let actuel = self.produit(id).await?;
        let code = v.code.clone().unwrap_or_else(|| actuel.code.clone());
        // Codes : le code principal + les secondaires (fournis, ou conservés).
        let secondaires = match v.codes_secondaires.clone() {
            Some(s) => s,
            None => actuel
                .codes
                .iter()
                .filter(|c| **c != actuel.code)
                .cloned()
                .collect(),
        };
        let mut codes = vec![code.clone()];
        for c in secondaires {
            if !codes.contains(&c) {
                codes.push(c);
            }
        }
        let mut tx = self.pool.begin().await?;
        verifier_references(&mut tx, v.categorie_id, v.emplacement_id).await?;
        verifier_codes_libres(&mut tx, &codes, id).await?;
        verifier_nom_libre(&mut tx, &v.nom, id).await?;
        sqlx::query(
            "UPDATE produits SET code = ?, nom = ?, description = ?, categorie_id = ?, \
             emplacement_id = ?, unite = ?, seuil_min = ?, prix_achat = ?, modifie_le = ? \
             WHERE id = ?",
        )
        .bind(&code)
        .bind(&v.nom)
        .bind(&v.description)
        .bind(v.categorie_id)
        .bind(v.emplacement_id)
        .bind(&v.unite)
        .bind(v.seuil_min)
        .bind(v.prix_achat)
        .bind(maintenant())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|e| Erreur::depuis_sqlx(e, "Ce code est déjà utilisé par un autre produit"))?;
        ecrire_codes(&mut tx, id, &codes).await?;
        if let Some(champs) = &v.champs {
            ecrire_champs(&mut tx, id, champs).await?;
        }
        tx.commit().await?;
        self.produit(id).await
    }

    /// Supprime un produit (l'historique des mouvements est conservé).
    /// Renvoie le nom du fichier photo éventuel, à supprimer par l'appelant.
    pub async fn supprimer_produit(&self, id: i64) -> Resultat<Option<String>> {
        let photo: Option<Option<String>> =
            sqlx::query_scalar("SELECT photo FROM produits WHERE id = ?")
                .bind(id)
                .fetch_optional(&self.pool)
                .await?;
        let Some(photo) = photo else {
            return Err(Erreur::introuvable("Produit introuvable"));
        };
        sqlx::query("DELETE FROM produits WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(photo)
    }

    /// Enregistre (ou retire) le nom de fichier de la photo d'un produit.
    /// Renvoie l'ancienne photo éventuelle.
    pub async fn definir_photo(&self, id: i64, photo: Option<&str>) -> Resultat<Option<String>> {
        let ancienne: Option<Option<String>> =
            sqlx::query_scalar("SELECT photo FROM produits WHERE id = ?")
                .bind(id)
                .fetch_optional(&self.pool)
                .await?;
        let Some(ancienne) = ancienne else {
            return Err(Erreur::introuvable("Produit introuvable"));
        };
        sqlx::query("UPDATE produits SET photo = ?, modifie_le = ? WHERE id = ?")
            .bind(photo)
            .bind(maintenant())
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(ancienne)
    }
}

impl Base {
    /// Tous les codes connus (pour signaler « nouveau » / « déjà en stock » à l'import).
    pub async fn tous_les_codes(&self) -> Resultat<std::collections::HashSet<String>> {
        let codes: Vec<String> = sqlx::query_scalar("SELECT code FROM codes_produit")
            .fetch_all(&self.pool)
            .await?;
        Ok(codes.into_iter().collect())
    }
}
