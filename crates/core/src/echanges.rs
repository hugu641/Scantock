//! Import / export CSV et sauvegarde / restauration de la base.
//!
//! Les CSV utilisent le séparateur `;`, la virgule décimale et un BOM UTF-8 :
//! ils s'ouvrent directement dans Excel en français.

use std::collections::HashMap;
use std::path::Path;

use serde::Serialize;

use crate::base::{nettoyer, nettoyer_code, Base};
use crate::erreur::{Erreur, Resultat};
use crate::modeles::{
    Champ, DemandeMouvement, DonneesProduit, FiltreMouvements, FiltreProduits, TypeMouvement,
    Utilisateur,
};

/// BOM UTF-8 attendu par Excel.
const BOM: &str = "\u{feff}";

/// Tables copiées lors d'une restauration, dans l'ordre des dépendances.
const TABLES: &[&str] = &[
    "categories",
    "emplacements",
    "utilisateurs",
    "produits",
    "codes_produit",
    "champs_produit",
    "mouvements",
    "reglages",
];

/// Formate un nombre à la française (virgule décimale, sans zéros inutiles).
pub fn nombre_fr(v: f64) -> String {
    let s = format!("{:.6}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.replace('.', ",")
}

/// Lit un nombre écrit à la française ou à l'anglaise (`1 234,5` ou `1234.5`).
pub fn lire_nombre(s: &str) -> Option<f64> {
    let s: String = s
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '\u{a0}' && *c != '\u{202f}')
        .collect();
    if s.is_empty() {
        return None;
    }
    let s = if s.contains(',') && s.contains('.') {
        // 1.234,56 → 1234.56
        s.replace('.', "").replace(',', ".")
    } else {
        s.replace(',', ".")
    };
    s.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Normalise un en-tête de colonne : minuscules, sans accents ni espaces.
fn normaliser_entete(s: &str) -> String {
    s.trim()
        .trim_start_matches('\u{feff}')
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'à' | 'â' | 'ä' => 'a',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            ' ' | '-' => '_',
            c => c,
        })
        .collect()
}

/// Protège une cellule contre l'injection de formules dans Excel.
fn cellule_sure(s: &str) -> String {
    if s.starts_with(['=', '+', '-', '@', '\t', '\r']) && lire_nombre(s).is_none() {
        format!("'{s}")
    } else {
        s.to_string()
    }
}

/// Compte-rendu d'un import CSV.
#[derive(Debug, Clone, Default, Serialize)]
pub struct RapportImport {
    pub crees: usize,
    pub modifies: usize,
    pub ignores: usize,
    pub erreurs: Vec<String>,
}

fn csv_vers_texte(w: csv::Writer<Vec<u8>>) -> Resultat<String> {
    let octets = w
        .into_inner()
        .map_err(|e| Erreur::Interne(format!("écriture CSV : {e}")))?;
    let texte = String::from_utf8(octets).map_err(|e| Erreur::Interne(e.to_string()))?;
    Ok(format!("{BOM}{texte}"))
}

fn erreur_csv(e: csv::Error) -> Erreur {
    Erreur::Interne(format!("écriture CSV : {e}"))
}

impl Base {
    /// Exporte tous les produits en CSV.
    pub async fn exporter_produits_csv(&self) -> Resultat<String> {
        let produits = self.produits(&FiltreProduits::default()).await?;
        let mut w = csv::WriterBuilder::new()
            .delimiter(b';')
            .from_writer(Vec::new());
        w.write_record([
            "code",
            "nom",
            "description",
            "categorie",
            "emplacement",
            "unite",
            "quantite",
            "seuil_min",
            "prix_achat",
            "codes_secondaires",
            "champs",
        ])
        .map_err(erreur_csv)?;
        for p in produits {
            let secondaires: Vec<&str> = p
                .codes
                .iter()
                .filter(|c| **c != p.code)
                .map(String::as_str)
                .collect();
            let champs: Vec<String> = p
                .champs
                .iter()
                .map(|c| format!("{}={}", c.cle, c.valeur))
                .collect();
            w.write_record([
                cellule_sure(&p.code),
                cellule_sure(&p.nom),
                cellule_sure(&p.description),
                cellule_sure(p.categorie_nom.as_deref().unwrap_or("")),
                cellule_sure(p.emplacement_nom.as_deref().unwrap_or("")),
                cellule_sure(&p.unite),
                nombre_fr(p.quantite),
                nombre_fr(p.seuil_min),
                p.prix_achat.map(nombre_fr).unwrap_or_default(),
                cellule_sure(&secondaires.join("|")),
                cellule_sure(&champs.join("|")),
            ])
            .map_err(erreur_csv)?;
        }
        csv_vers_texte(w)
    }

    /// Exporte l'historique des mouvements en CSV.
    pub async fn exporter_mouvements_csv(&self, f: &FiltreMouvements) -> Resultat<String> {
        let mut filtre = f.clone();
        filtre.limite = Some(f.limite.unwrap_or(10_000));
        let page = self.mouvements(&filtre).await?;
        let mut w = csv::WriterBuilder::new()
            .delimiter(b';')
            .from_writer(Vec::new());
        w.write_record([
            "date",
            "type",
            "code",
            "produit",
            "quantite",
            "stock_avant",
            "stock_apres",
            "emplacement_source",
            "emplacement_destination",
            "utilisateur",
            "note",
        ])
        .map_err(erreur_csv)?;
        for m in page.mouvements {
            w.write_record([
                m.date.clone(),
                m.type_mouvement.clone(),
                cellule_sure(&m.produit_code),
                cellule_sure(&m.produit_nom),
                nombre_fr(m.quantite),
                nombre_fr(m.stock_avant),
                nombre_fr(m.stock_apres),
                cellule_sure(m.emplacement_source.as_deref().unwrap_or("")),
                cellule_sure(m.emplacement_dest.as_deref().unwrap_or("")),
                cellule_sure(&m.utilisateur_nom),
                cellule_sure(&m.note),
            ])
            .map_err(erreur_csv)?;
        }
        csv_vers_texte(w)
    }

    /// Importe des produits depuis un CSV (séparateur `;`, `,` ou tabulation détecté).
    ///
    /// Les produits existants (même code) sont mis à jour ; si la quantité diffère,
    /// un mouvement d'inventaire est enregistré.
    pub async fn importer_produits_csv(
        &self,
        contenu: &str,
        auteur: Option<&Utilisateur>,
    ) -> Resultat<RapportImport> {
        let contenu = contenu.trim_start_matches('\u{feff}');
        let premiere = contenu.lines().next().unwrap_or("");
        let compter = |sep: u8| premiere.bytes().filter(|b| *b == sep).count();
        let separateur = b"\t,".iter().copied().fold(b';', |meilleur, sep| {
            if compter(sep) > compter(meilleur) {
                sep
            } else {
                meilleur
            }
        });
        let mut r = csv::ReaderBuilder::new()
            .delimiter(separateur)
            .flexible(true)
            .from_reader(contenu.as_bytes());
        let entetes: Vec<String> = r
            .headers()
            .map_err(|e| Erreur::invalide(format!("En-tête CSV illisible : {e}")))?
            .iter()
            .map(normaliser_entete)
            .collect();
        let col: HashMap<&str, usize> = entetes
            .iter()
            .enumerate()
            .map(|(i, h)| (h.as_str(), i))
            .collect();
        let idx = |noms: &[&str]| noms.iter().find_map(|n| col.get(n).copied());
        let i_nom = idx(&["nom", "name", "designation", "libelle"])
            .ok_or_else(|| Erreur::invalide("Colonne « nom » absente du fichier CSV"))?;
        let i_code = idx(&["code", "code_barre", "ean", "reference", "ref"]);
        let i_desc = idx(&["description"]);
        let i_cat = idx(&["categorie", "category"]);
        let i_empl = idx(&["emplacement", "location"]);
        let i_unite = idx(&["unite", "unit"]);
        let i_qte = idx(&["quantite", "qte", "stock", "quantity"]);
        let i_seuil = idx(&["seuil_min", "seuil", "minimum"]);
        let i_prix = idx(&["prix_achat", "prix", "price"]);
        let i_codes = idx(&["codes_secondaires", "autres_codes"]);
        let i_champs = idx(&["champs"]);

        let mut rapport = RapportImport::default();
        for (n, enreg) in r.records().enumerate() {
            let ligne = n + 2; // +1 pour l'en-tête, +1 car on compte à partir de 1
            let enreg = match enreg {
                Ok(e) => e,
                Err(e) => {
                    rapport.erreurs.push(format!("Ligne {ligne} : {e}"));
                    continue;
                }
            };
            let champ = |i: Option<usize>| -> Option<String> {
                i.and_then(|i| enreg.get(i)).map(|s| {
                    // Retire l'apostrophe de protection ajoutée à l'export.
                    let s = s.trim();
                    s.strip_prefix('\'').unwrap_or(s).to_string()
                })
            };
            let nom = champ(Some(i_nom)).unwrap_or_default();
            if nom.trim().is_empty() && enreg.iter().all(|c| c.trim().is_empty()) {
                rapport.ignores += 1;
                continue;
            }
            let resultat = self
                .importer_ligne(
                    LigneImport {
                        code: champ(i_code)
                            .map(|c| nettoyer_code(&c))
                            .filter(|c| !c.is_empty()),
                        nom,
                        description: champ(i_desc),
                        categorie: champ(i_cat),
                        emplacement: champ(i_empl),
                        unite: champ(i_unite).filter(|u| !u.is_empty()),
                        quantite: champ(i_qte).as_deref().and_then(lire_nombre),
                        seuil: champ(i_seuil).as_deref().and_then(lire_nombre),
                        prix: champ(i_prix).as_deref().and_then(lire_nombre),
                        codes: champ(i_codes).map(|s| {
                            s.split('|')
                                .map(nettoyer_code)
                                .filter(|c| !c.is_empty())
                                .collect()
                        }),
                        champs: champ(i_champs).map(|s| {
                            s.split('|')
                                .filter_map(|kv| {
                                    let (k, v) = kv.split_once('=')?;
                                    Some(Champ {
                                        cle: nettoyer(k),
                                        valeur: nettoyer(v),
                                    })
                                })
                                .collect()
                        }),
                    },
                    auteur,
                    &OptionsImport {
                        mode: ModeQuantite::Remplacer,
                        note: "Import CSV",
                        fusion: false,
                    },
                )
                .await;
            match resultat {
                Ok(true) => rapport.crees += 1,
                Ok(false) => rapport.modifies += 1,
                Err(e) => rapport.erreurs.push(format!("Ligne {ligne} : {e}")),
            }
        }
        Ok(rapport)
    }

    /// Importe une ligne ; renvoie `true` si le produit a été créé.
    /// Importe des lignes déjà interprétées (assistant d'import) : les codes
    /// secondaires et champs personnalisés s'ajoutent à ceux des articles existants.
    pub async fn importer_lignes(
        &self,
        lignes: Vec<LigneImport>,
        mode: ModeQuantite,
        auteur: Option<&Utilisateur>,
    ) -> Resultat<RapportImport> {
        let mut rapport = RapportImport::default();
        let options = OptionsImport {
            mode,
            note: "Import de fichier",
            fusion: true,
        };
        for (n, l) in lignes.into_iter().enumerate() {
            let libelle = if l.nom.is_empty() {
                l.code.clone().unwrap_or_default()
            } else {
                l.nom.clone()
            };
            match self.importer_ligne(l, auteur, &options).await {
                Ok(true) => rapport.crees += 1,
                Ok(false) => rapport.modifies += 1,
                Err(e) => rapport
                    .erreurs
                    .push(format!("Article {} ({libelle}) : {e}", n + 1)),
            }
        }
        Ok(rapport)
    }

    async fn importer_ligne(
        &self,
        l: LigneImport,
        auteur: Option<&Utilisateur>,
        options: &OptionsImport<'_>,
    ) -> Resultat<bool> {
        let categorie_id = match &l.categorie {
            Some(c) => self.categorie_par_nom_ou_creer(c).await?,
            None => None,
        };
        let emplacement_id = match &l.emplacement {
            Some(e) => self.emplacement_par_nom_ou_creer(e).await?,
            None => None,
        };
        let mut l = l;
        let mut existant = match &l.code {
            Some(c) => self.produit_par_code(c).await?,
            None => None,
        };
        // Même nom qu'un article existant mais autre code : pas de doublon, le code
        // du fichier s'ajoute à l'article existant.
        if existant.is_none() && !l.nom.trim().is_empty() {
            if let Some(p) = self.produit_par_nom(&l.nom).await? {
                if let Some(c) = l.code.take() {
                    let mut codes: Vec<String> =
                        p.codes.iter().filter(|x| **x != p.code).cloned().collect();
                    codes.extend(l.codes.take().unwrap_or_default());
                    codes.push(c);
                    codes.retain(|x| *x != p.code);
                    codes.dedup();
                    l.codes = Some(codes);
                }
                existant = Some(p);
            }
        }
        match existant {
            None => {
                self.creer_produit(
                    &DonneesProduit {
                        code: l.code,
                        codes_secondaires: l.codes,
                        nom: l.nom,
                        description: l.description,
                        categorie_id,
                        emplacement_id,
                        unite: l.unite,
                        quantite: l.quantite,
                        seuil_min: l.seuil,
                        prix_achat: l.prix,
                        champs: l.champs,
                    },
                    auteur,
                )
                .await?;
                Ok(true)
            }
            Some(p) => {
                // Fusion : codes et champs du fichier s'ajoutent aux existants.
                let (codes, champs) = if options.fusion {
                    let codes = l.codes.map(|nouveaux| {
                        let mut tous: Vec<String> =
                            p.codes.iter().filter(|c| **c != p.code).cloned().collect();
                        for c in nouveaux {
                            if !tous.contains(&c) && c != p.code {
                                tous.push(c);
                            }
                        }
                        tous
                    });
                    let champs = l.champs.map(|nouveaux| {
                        let mut tous = p.champs.clone();
                        for c in nouveaux {
                            match tous.iter_mut().find(|x| x.cle.eq_ignore_ascii_case(&c.cle)) {
                                Some(x) => x.valeur = c.valeur,
                                None => tous.push(c),
                            }
                        }
                        tous
                    });
                    (codes, champs)
                } else {
                    (l.codes, l.champs)
                };
                // Les colonnes absentes ou vides conservent la valeur actuelle.
                let nom = if l.nom.trim().is_empty() {
                    p.nom.clone()
                } else {
                    l.nom
                };
                self.modifier_produit(
                    p.id,
                    &DonneesProduit {
                        code: Some(p.code.clone()),
                        codes_secondaires: codes,
                        nom,
                        description: l.description.or(Some(p.description.clone())),
                        categorie_id: categorie_id.or(p.categorie_id),
                        emplacement_id: emplacement_id.or(p.emplacement_id),
                        unite: l.unite.or(Some(p.unite.clone())),
                        quantite: None,
                        seuil_min: l.seuil.or(Some(p.seuil_min)),
                        prix_achat: l.prix.or(p.prix_achat),
                        champs,
                    },
                )
                .await?;
                if let Some(q) = l.quantite {
                    let demande = match options.mode {
                        ModeQuantite::Remplacer if (q - p.quantite).abs() > 1e-9 => {
                            Some((TypeMouvement::Inventaire, q))
                        }
                        ModeQuantite::Ajouter if q > 0.0 => Some((TypeMouvement::Entree, q)),
                        _ => None,
                    };
                    if let Some((type_mouvement, quantite)) = demande {
                        self.enregistrer_mouvement(
                            p.id,
                            &DemandeMouvement {
                                type_mouvement,
                                quantite,
                                emplacement_id: None,
                                note: Some(options.note.into()),
                            },
                            auteur,
                        )
                        .await?;
                    }
                }
                Ok(false)
            }
        }
    }

    /// Écrit une copie cohérente de la base dans `destination` (`VACUUM INTO`).
    pub async fn sauvegarder(&self, destination: &Path) -> Resultat<()> {
        if destination.exists() {
            std::fs::remove_file(destination)
                .map_err(|e| Erreur::Interne(format!("sauvegarde : {e}")))?;
        }
        let chemin = destination
            .to_str()
            .ok_or_else(|| Erreur::Interne("chemin de sauvegarde invalide".into()))?;
        sqlx::query("VACUUM INTO ?")
            .bind(chemin)
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    /// Restaure la base à partir d'une sauvegarde Scantock.
    ///
    /// Le contenu est recopié table par table dans une transaction : la base reste
    /// ouverte et utilisable par les autres appareils. Toutes les sessions sont fermées.
    pub async fn restaurer(&self, source: &Path) -> Resultat<()> {
        let chemin = source
            .to_str()
            .ok_or_else(|| Erreur::Interne("chemin de restauration invalide".into()))?;
        let mut conn = self.pool.acquire().await?;
        sqlx::query("ATTACH DATABASE ? AS restauration")
            .bind(chemin)
            .execute(&mut *conn)
            .await
            .map_err(|_| Erreur::invalide("Ce fichier n'est pas une sauvegarde Scantock valide"))?;
        let resultat = copier_tables(&mut conn).await;
        // On détache dans tous les cas.
        let _ = sqlx::query("DETACH DATABASE restauration")
            .execute(&mut *conn)
            .await;
        resultat
    }
}

/// Données d'une ligne importée (CSV ou assistant d'import).
#[derive(Debug, Clone, Default, Serialize)]
pub struct LigneImport {
    pub code: Option<String>,
    pub nom: String,
    pub description: Option<String>,
    pub categorie: Option<String>,
    pub emplacement: Option<String>,
    pub unite: Option<String>,
    pub quantite: Option<f64>,
    pub seuil: Option<f64>,
    pub prix: Option<f64>,
    pub codes: Option<Vec<String>>,
    pub champs: Option<Vec<Champ>>,
}

/// Signification des quantités d'un fichier importé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModeQuantite {
    /// Le fichier donne le stock réel : la quantité remplace l'actuelle (inventaire).
    Remplacer,
    /// Le fichier donne des quantités reçues : elles s'ajoutent au stock (entrée).
    Ajouter,
}

/// Options d'import d'une ligne.
struct OptionsImport<'a> {
    mode: ModeQuantite,
    note: &'a str,
    /// Vrai : codes secondaires et champs personnalisés s'ajoutent aux existants
    /// au lieu de les remplacer.
    fusion: bool,
}

/// Copie les tables de la base attachée `restauration` vers la base principale.
async fn copier_tables(conn: &mut sqlx::SqliteConnection) -> Resultat<()> {
    // Vérification : la sauvegarde doit venir de la même version du schéma.
    let version_source: Option<i64> =
        sqlx::query_scalar("SELECT MAX(version) FROM restauration._sqlx_migrations")
            .fetch_one(&mut *conn)
            .await
            .map_err(|_| Erreur::invalide("Ce fichier n'est pas une sauvegarde Scantock valide"))?;
    let version_locale: Option<i64> =
        sqlx::query_scalar("SELECT MAX(version) FROM main._sqlx_migrations")
            .fetch_one(&mut *conn)
            .await?;
    if version_source != version_locale {
        return Err(Erreur::invalide(
            "Cette sauvegarde provient d'une autre version de Scantock",
        ));
    }
    let nb_admins: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM restauration.utilisateurs WHERE role = 'admin'")
            .fetch_one(&mut *conn)
            .await
            .map_err(|_| Erreur::invalide("Ce fichier n'est pas une sauvegarde Scantock valide"))?;
    if nb_admins == 0 {
        return Err(Erreur::invalide(
            "La sauvegarde ne contient aucun administrateur",
        ));
    }

    sqlx::query("PRAGMA foreign_keys = OFF")
        .execute(&mut *conn)
        .await?;
    let resultat: Resultat<()> = async {
        sqlx::query("BEGIN IMMEDIATE").execute(&mut *conn).await?;
        let copie: Resultat<()> = async {
            sqlx::query("DELETE FROM main.sessions")
                .execute(&mut *conn)
                .await?;
            for t in TABLES.iter().rev() {
                sqlx::query(&format!("DELETE FROM main.{t}"))
                    .execute(&mut *conn)
                    .await?;
            }
            for t in TABLES {
                sqlx::query(&format!(
                    "INSERT INTO main.{t} SELECT * FROM restauration.{t}"
                ))
                .execute(&mut *conn)
                .await
                .map_err(|e| Erreur::invalide(format!("Sauvegarde incompatible ({t}) : {e}")))?;
            }
            Ok(())
        }
        .await;
        match copie {
            Ok(()) => {
                sqlx::query("COMMIT").execute(&mut *conn).await?;
                Ok(())
            }
            Err(e) => {
                let _ = sqlx::query("ROLLBACK").execute(&mut *conn).await;
                Err(e)
            }
        }
    }
    .await;
    sqlx::query("PRAGMA foreign_keys = ON")
        .execute(&mut *conn)
        .await?;
    resultat
}
