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

    /// Exporte tout le stock dans un classeur Excel (.xlsx) de plusieurs onglets :
    /// résumé, articles (avec valeur, état, consommation), à commander,
    /// par catégorie, par emplacement et mouvements des 90 derniers jours.
    pub async fn exporter_classeur(&self) -> Resultat<Vec<u8>> {
        use crate::classeur::{ecrire_xlsx, Cellule as C, Feuille};
        let produits = self.produits(&FiltreProduits::default()).await?;
        let devise = self
            .reglage("devise")
            .await?
            .filter(|d| !d.trim().is_empty())
            .map(|d| match d.trim() {
                "EUR" => "€".to_string(),
                "USD" | "CAD" => "$".to_string(),
                "GBP" => "£".to_string(),
                "XOF" | "XAF" => "FCFA".to_string(),
                autre => autre.to_string(),
            })
            .unwrap_or_else(|| "€".into());
        let nom_magasin = self.reglage("nom_entreprise").await?.unwrap_or_default();
        let maintenant = chrono::Utc::now();
        let depuis = (maintenant - chrono::Duration::days(90))
            .format("%Y-%m-%d")
            .to_string();
        let mouvements = self
            .mouvements(&FiltreMouvements {
                depuis: Some(depuis),
                limite: Some(20_000),
                ..Default::default()
            })
            .await?
            .mouvements;
        let limite_30 = (maintenant - chrono::Duration::days(30)).to_rfc3339();
        // Sorties sur 30 jours et dernier mouvement, par article.
        let mut sorties_30: HashMap<i64, f64> = HashMap::new();
        let mut dernier: HashMap<i64, String> = HashMap::new();
        for m in &mouvements {
            let Some(id) = m.produit_id else { continue };
            if m.type_mouvement == "sortie" && m.date >= limite_30 {
                *sorties_30.entry(id).or_default() += m.quantite.abs();
            }
            let d = dernier.entry(id).or_default();
            if m.date > *d {
                *d = m.date.clone();
            }
        }
        let date_lisible = |d: &str| -> String {
            chrono::DateTime::parse_from_rfc3339(d)
                .map(|t| {
                    t.with_timezone(&chrono::Local)
                        .format("%d/%m/%Y %H:%M")
                        .to_string()
                })
                .unwrap_or_else(|_| d.replace('T', " ").chars().take(16).collect())
        };
        let etat = |p: &crate::modeles::Produit| -> &'static str {
            if p.quantite <= 0.0 {
                "Rupture"
            } else if p.stock_bas {
                "Stock bas"
            } else {
                "OK"
            }
        };
        let valeur = |p: &crate::modeles::Produit| p.prix_achat.map(|x| x * p.quantite.max(0.0));
        // Champs libres : une colonne par nom de champ.
        let mut cles_champs: Vec<String> = vec![];
        for p in &produits {
            for c in &p.champs {
                if !cles_champs.contains(&c.cle) {
                    cles_champs.push(c.cle.clone());
                }
            }
        }
        let texte = |s: &str| {
            if s.is_empty() {
                C::Vide
            } else {
                C::Texte(s.to_string())
            }
        };
        let montant = |v: Option<f64>| v.map(C::Montant).unwrap_or(C::Vide);

        // Articles
        let mut titres: Vec<String> = [
            "Code",
            "Nom",
            "Catégorie",
            "Emplacement",
            "Quantité",
            "Unité",
            "Seuil mini",
            "État",
            "Prix d'achat",
            "Valeur du stock",
            "Sorties 30 j",
            "Dernier mouvement",
            "Autres codes",
            "Description",
        ]
        .map(String::from)
        .to_vec();
        titres.extend(cles_champs.iter().cloned());
        titres.extend(["Créé le", "Modifié le"].map(String::from));
        let mut articles = Feuille {
            nom: "Articles".into(),
            titres,
            ..Default::default()
        };
        for p in &produits {
            let autres: Vec<&str> = p
                .codes
                .iter()
                .filter(|c| **c != p.code)
                .map(String::as_str)
                .collect();
            let mut l = vec![
                C::Texte(p.code.clone()),
                C::Texte(p.nom.clone()),
                texte(p.categorie_nom.as_deref().unwrap_or("")),
                texte(p.emplacement_nom.as_deref().unwrap_or("")),
                C::Nombre(p.quantite),
                texte(&p.unite),
                C::Nombre(p.seuil_min),
                C::Texte(etat(p).into()),
                montant(p.prix_achat),
                montant(valeur(p)),
                C::Nombre(sorties_30.get(&p.id).copied().unwrap_or(0.0)),
                dernier
                    .get(&p.id)
                    .map(|d| C::Texte(date_lisible(d)))
                    .unwrap_or(C::Vide),
                texte(&autres.join(", ")),
                texte(&p.description),
            ];
            for cle in &cles_champs {
                l.push(texte(
                    p.champs
                        .iter()
                        .find(|c| &c.cle == cle)
                        .map(|c| c.valeur.as_str())
                        .unwrap_or(""),
                ));
            }
            l.push(C::Texte(date_lisible(&p.cree_le)));
            l.push(C::Texte(date_lisible(&p.modifie_le)));
            articles.lignes.push(l);
        }

        // À commander
        let champ = |p: &crate::modeles::Produit, mots: &[&str]| -> String {
            p.champs
                .iter()
                .find(|c| {
                    let k = crate::import_fichier::normaliser(&c.cle);
                    mots.iter().any(|m| k.contains(m))
                })
                .map(|c| c.valeur.clone())
                .unwrap_or_default()
        };
        let mut a_commander = Feuille {
            nom: "À commander".into(),
            titres: [
                "Code",
                "Nom",
                "Quantité",
                "Seuil mini",
                "Manque",
                "Sorties 30 j",
                "Fournisseur",
                "Référence fournisseur",
                "Prix d'achat",
                "Coût estimé",
                "Emplacement",
            ]
            .map(String::from)
            .to_vec(),
            ..Default::default()
        };
        let mut bas: Vec<&crate::modeles::Produit> = produits
            .iter()
            .filter(|p| p.stock_bas || p.quantite <= 0.0)
            .collect();
        bas.sort_by(|a, b| a.quantite.total_cmp(&b.quantite));
        for p in bas {
            let manque = (p.seuil_min - p.quantite).max(0.0);
            a_commander.lignes.push(vec![
                C::Texte(p.code.clone()),
                C::Texte(p.nom.clone()),
                C::Nombre(p.quantite),
                C::Nombre(p.seuil_min),
                C::Nombre(manque),
                C::Nombre(sorties_30.get(&p.id).copied().unwrap_or(0.0)),
                texte(&champ(p, &["fournisseur"])),
                texte(&champ(p, &["reference", "ref"])),
                montant(p.prix_achat),
                montant(p.prix_achat.map(|x| x * manque)),
                texte(p.emplacement_nom.as_deref().unwrap_or("")),
            ]);
        }

        // Regroupements par catégorie et par emplacement.
        let regrouper = |nom: &str, cle: &dyn Fn(&crate::modeles::Produit) -> String| {
            let mut groupes: Vec<(String, usize, f64, usize, f64)> = vec![];
            for p in &produits {
                let k = cle(p);
                let i = match groupes.iter().position(|g| g.0 == k) {
                    Some(i) => i,
                    None => {
                        groupes.push((k, 0, 0.0, 0, 0.0));
                        groupes.len() - 1
                    }
                };
                let g = &mut groupes[i];
                g.1 += 1;
                g.2 += p.quantite;
                if p.stock_bas || p.quantite <= 0.0 {
                    g.3 += 1;
                }
                g.4 += valeur(p).unwrap_or(0.0);
            }
            groupes.sort_by_key(|a| a.0.to_lowercase());
            Feuille {
                nom: format!("Par {}", nom.to_lowercase()),
                titres: [nom, "Articles", "Quantité totale", "À commander", "Valeur"]
                    .map(String::from)
                    .to_vec(),
                lignes: groupes
                    .into_iter()
                    .map(|g| {
                        vec![
                            C::Texte(g.0),
                            C::Nombre(g.1 as f64),
                            C::Nombre(g.2),
                            C::Nombre(g.3 as f64),
                            C::Montant(g.4),
                        ]
                    })
                    .collect(),
                largeurs: vec![],
            }
        };
        let sans = |s: Option<&str>, defaut: &str| {
            s.filter(|s| !s.is_empty()).unwrap_or(defaut).to_string()
        };
        let par_categorie = regrouper("Catégorie", &|p| {
            sans(p.categorie_nom.as_deref(), "(sans catégorie)")
        });
        let par_emplacement = regrouper("Emplacement", &|p| {
            sans(p.emplacement_nom.as_deref(), "(sans emplacement)")
        });

        // Mouvements
        let type_lisible = |t: &str| match t {
            "entree" => "Entrée",
            "sortie" => "Sortie",
            "inventaire" => "Inventaire",
            "transfert" => "Transfert",
            _ => "",
        };
        let mut feuille_mouvements = Feuille {
            nom: "Mouvements (90 j)".into(),
            titres: [
                "Date",
                "Type",
                "Code",
                "Article",
                "Quantité",
                "Stock avant",
                "Stock après",
                "De",
                "Vers",
                "Par",
                "Note",
            ]
            .map(String::from)
            .to_vec(),
            ..Default::default()
        };
        for m in &mouvements {
            feuille_mouvements.lignes.push(vec![
                C::Texte(date_lisible(&m.date)),
                C::Texte(
                    Some(type_lisible(&m.type_mouvement))
                        .filter(|t| !t.is_empty())
                        .unwrap_or(&m.type_mouvement)
                        .to_string(),
                ),
                C::Texte(m.produit_code.clone()),
                C::Texte(m.produit_nom.clone()),
                C::Nombre(m.quantite),
                C::Nombre(m.stock_avant),
                C::Nombre(m.stock_apres),
                texte(m.emplacement_source.as_deref().unwrap_or("")),
                texte(m.emplacement_dest.as_deref().unwrap_or("")),
                texte(&m.utilisateur_nom),
                texte(&m.note),
            ]);
        }

        // Résumé
        let ruptures = produits.iter().filter(|p| p.quantite <= 0.0).count();
        let stock_bas = produits
            .iter()
            .filter(|p| p.stock_bas && p.quantite > 0.0)
            .count();
        let valeur_totale: f64 = produits.iter().filter_map(valeur).sum();
        let sans_prix = produits.iter().filter(|p| p.prix_achat.is_none()).count();
        let sorties: f64 = sorties_30.values().sum();
        let ligne = |k: &str, v: C| vec![C::Gras(k.to_string()), v];
        let mut resume = Feuille {
            nom: "Résumé".into(),
            largeurs: vec![34.0, 26.0],
            ..Default::default()
        };
        resume.lignes = vec![
            vec![C::Gras(if nom_magasin.trim().is_empty() {
                "Scantock — état du stock".to_string()
            } else {
                format!("{} — état du stock", nom_magasin.trim())
            })],
            ligne(
                "Exporté le",
                C::Texte(chrono::Local::now().format("%d/%m/%Y à %H:%M").to_string()),
            ),
            vec![],
            ligne("Articles", C::Nombre(produits.len() as f64)),
            ligne(
                "Quantité totale en stock",
                C::Nombre(produits.iter().map(|p| p.quantite).sum()),
            ),
            ligne("Valeur du stock (prix d'achat)", C::Montant(valeur_totale)),
            ligne("Articles sans prix d'achat", C::Nombre(sans_prix as f64)),
            ligne("En rupture", C::Nombre(ruptures as f64)),
            ligne("Sous le seuil minimum", C::Nombre(stock_bas as f64)),
            ligne(
                "Lignes à commander",
                C::Nombre(a_commander.lignes.len() as f64),
            ),
            ligne("Sorties sur 30 jours (quantité)", C::Nombre(sorties)),
            ligne(
                "Mouvements sur 90 jours",
                C::Nombre(mouvements.len() as f64),
            ),
            vec![],
            vec![C::Texte(
                "Onglets : Articles, À commander, Par catégorie, Par emplacement, Mouvements."
                    .into(),
            )],
        ];
        ecrire_xlsx(
            &[
                resume,
                articles,
                a_commander,
                par_categorie,
                par_emplacement,
                feuille_mouvements,
            ],
            &devise,
        )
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
