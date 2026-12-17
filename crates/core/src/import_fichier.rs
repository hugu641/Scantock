//! Assistant d'import : lit un fichier Excel / LibreOffice / CSV (ou Google Sheets
//! exporté) et devine tout seul comment il est organisé.
//!
//! L'analyse imite ce que ferait une personne qui découvre le fichier :
//! - trouver la ligne des titres (le tableau ne commence pas toujours en haut) ;
//! - deviner le rôle de chaque colonne à partir de son titre (« Désignation »,
//!   « Qté », « Réf »…) ET de son contenu (codes EAN valides, nombres, petites
//!   listes répétées comme des catégories, emplacements « A1 », unités…) ;
//! - ignorer les lignes vides, les titres répétés et les lignes « TOTAL » ;
//! - comprendre « 12 pcs », « 1 234,50 € », « 3,5 kg ».
//!
//! Chaque choix est expliqué et noté (confiance) ; l'utilisateur peut corriger
//! avant d'importer. Tout fonctionne hors ligne.

use std::collections::HashSet;
use std::io::Cursor;

use calamine::{open_workbook_auto_from_rs, Data, Reader};
use serde::{Deserialize, Serialize};

use crate::base::nettoyer_code;
use crate::documents::{
    lignes_texte, lire_word, lire_writer, texte_pdf, type_fichier, TypeFichier,
};
use crate::echanges::{lire_nombre, LigneImport, ModeQuantite};
use crate::erreur::{Erreur, Resultat};
use crate::modeles::Champ;

/// Limites de sécurité (fichiers énormes ou malformés).
const MAX_LIGNES: usize = 50_000;
const MAX_COLONNES: usize = 80;
/// Nombre de lignes examinées pour trouver les titres.
const LIGNES_ENTETE: usize = 20;

/// Une feuille de calcul : cellules converties en texte.
#[derive(Debug, Clone)]
pub struct Feuille {
    pub nom: String,
    pub lignes: Vec<Vec<String>>,
}

/// Rôle d'une colonne du fichier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Code,
    CodeSecondaire,
    Nom,
    Description,
    Categorie,
    Emplacement,
    Quantite,
    Unite,
    SeuilMin,
    PrixAchat,
    /// Gardée comme champ personnalisé (Fournisseur, Marque…).
    Champ,
    Ignorer,
}

impl Role {
    /// Rôles qu'une seule colonne peut avoir.
    const UNIQUES: [Role; 10] = [
        Role::Code,
        Role::CodeSecondaire,
        Role::Nom,
        Role::Description,
        Role::Categorie,
        Role::Emplacement,
        Role::Quantite,
        Role::Unite,
        Role::SeuilMin,
        Role::PrixAchat,
    ];
}

// ---------------------------------------------------------------- Lecture

/// Formate un nombre de cellule sans « .0 » inutile (les EAN sont souvent des nombres).
fn texte_nombre(f: f64) -> String {
    if f.fract() == 0.0 && f.abs() < 1e15 {
        format!("{}", f as i64)
    } else {
        let s = format!("{f}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn texte_cellule(d: &Data) -> String {
    match d {
        Data::Empty => String::new(),
        Data::String(s) => s.trim().to_string(),
        Data::Float(f) => texte_nombre(*f),
        Data::Int(i) => i.to_string(),
        Data::Bool(b) => (if *b { "oui" } else { "non" }).to_string(),
        Data::Error(_) => String::new(),
        autre => autre.to_string().trim().to_string(),
    }
}

/// Supprime les cellules vides en fin de ligne.
fn tronquer(mut l: Vec<String>) -> Vec<String> {
    while l.last().is_some_and(|c| c.is_empty()) {
        l.pop();
    }
    l.truncate(MAX_COLONNES);
    l
}

/// Décode un texte : UTF-8, sinon Windows-1252 (CSV « ANSI » d'Excel).
pub fn decoder_texte(octets: &[u8]) -> String {
    let octets = octets.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(octets);
    match std::str::from_utf8(octets) {
        Ok(s) => s.to_string(),
        Err(_) => octets
            .iter()
            .map(|&b| match b {
                0x80 => '€',
                0x8C => 'Œ',
                0x9C => 'œ',
                0x92 => '\'',
                0x96 => '–',
                0x97 => '—',
                0x9F => 'Ÿ',
                b => char::from(b),
            })
            .collect(),
    }
}

/// Lit un classeur (xlsx, xls, xlsb, ods) ou un fichier texte (CSV, TSV).
pub fn lire_classeur(octets: &[u8], nom_fichier: &str) -> Resultat<Vec<Feuille>> {
    let nom_court = nom_fichier
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(nom_fichier)
        .to_string();
    let document = |lignes: Vec<Vec<String>>| -> Resultat<Vec<Feuille>> {
        let lignes: Vec<Vec<String>> = lignes.into_iter().take(MAX_LIGNES).map(tronquer).collect();
        if lignes.iter().all(|l| l.is_empty()) {
            return Err(Erreur::invalide(
                "Le document ne contient aucun texte lisible",
            ));
        }
        Ok(vec![Feuille {
            nom: nom_court.clone(),
            lignes,
        }])
    };
    match type_fichier(octets, nom_fichier) {
        TypeFichier::Word => {
            return document(
                lire_word(octets).ok_or_else(|| Erreur::invalide("Document Word illisible"))?,
            )
        }
        TypeFichier::Writer => {
            return document(
                lire_writer(octets)
                    .ok_or_else(|| Erreur::invalide("Document LibreOffice illisible"))?,
            )
        }
        TypeFichier::Pdf => {
            let texte = texte_pdf(octets).unwrap_or_default();
            if texte.trim().is_empty() {
                return Err(Erreur::invalide(
                    "Ce PDF ne contient pas de texte (document scanné) : prenez-le en photo \
                     et envoyez la photo, l'assistant IA saura la lire.",
                ));
            }
            return document(lignes_texte(&texte));
        }
        TypeFichier::Image => {
            return Err(Erreur::invalide(
                "Pour lire une photo, configurez l'assistant IA (Réglages → Assistant IA) \
                 avec un modèle qui comprend les images (Google Gemini par exemple).",
            ))
        }
        TypeFichier::WordAncien => {
            return Err(Erreur::invalide(
                "Ancien format Word (.doc) : ouvrez-le et enregistrez-le en .docx ou en PDF.",
            ))
        }
        TypeFichier::Tableur | TypeFichier::Texte => {}
    }
    let tableur = octets.starts_with(b"PK\x03\x04") // xlsx, ods (archive zip)
        || octets.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]); // xls
    if tableur {
        let mut classeur =
            open_workbook_auto_from_rs(Cursor::new(octets.to_vec())).map_err(|_| {
                Erreur::invalide(
                    "Fichier illisible : est-ce bien un fichier Excel ou LibreOffice ?",
                )
            })?;
        let mut feuilles = Vec::new();
        for nom in classeur.sheet_names() {
            let Ok(plage) = classeur.worksheet_range(&nom) else {
                continue;
            };
            let lignes: Vec<Vec<String>> = plage
                .rows()
                .take(MAX_LIGNES)
                .map(|r| tronquer(r.iter().map(texte_cellule).collect()))
                .collect();
            if lignes.iter().any(|l| !l.is_empty()) {
                feuilles.push(Feuille { nom, lignes });
            }
        }
        if feuilles.is_empty() {
            return Err(Erreur::invalide("Le classeur ne contient aucune donnée"));
        }
        return Ok(feuilles);
    }
    let texte = decoder_texte(octets);
    if texte.trim().is_empty() {
        return Err(Erreur::invalide("Le fichier est vide"));
    }
    // Séparateur : celui qui découpe les premières lignes de façon la plus régulière.
    let premieres: Vec<&str> = texte
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(10)
        .collect();
    let separateur = b";\t,|"
        .iter()
        .copied()
        .max_by_key(|&sep| {
            let comptes: Vec<usize> = premieres
                .iter()
                .map(|l| l.bytes().filter(|b| *b == sep).count())
                .collect();
            let min = comptes.iter().copied().min().unwrap_or(0);
            let max = comptes.iter().copied().max().unwrap_or(0);
            // Régularité d'abord, puis nombre de colonnes.
            (min > 0, usize::MAX - (max - min), min)
        })
        .unwrap_or(b';');
    let mut lecteur = csv::ReaderBuilder::new()
        .delimiter(separateur)
        .has_headers(false)
        .flexible(true)
        .from_reader(texte.as_bytes());
    let lignes: Vec<Vec<String>> = lecteur
        .records()
        .take(MAX_LIGNES)
        .filter_map(|r| r.ok())
        .map(|r| tronquer(r.iter().map(|c| c.trim().to_string()).collect()))
        .collect();
    let nom = nom_fichier
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(nom_fichier)
        .to_string();
    Ok(vec![Feuille { nom, lignes }])
}

// ------------------------------------------------------------- Vocabulaire

/// Texte simplifié : minuscules, sans accents, mots séparés par une espace.
pub fn normaliser(s: &str) -> String {
    let mut r = String::with_capacity(s.len());
    for c in s.to_lowercase().chars() {
        let c = match c {
            'à' | 'â' | 'ä' | 'á' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' => 'i',
            'ô' | 'ö' | 'ó' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            'œ' => 'o',
            '²' => '2',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        };
        r.push(c);
    }
    r.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Titres de colonnes reconnus pour chaque rôle (forme normalisée), en français,
/// anglais, espagnol et allemand.
const TITRES: &[(Role, &[&str])] = &[
    (
        Role::Code,
        &[
            "code",
            "code barre",
            "code barres",
            "codebarre",
            "codebarres",
            "barcode",
            "bar code",
            "ean",
            "ean13",
            "ean 13",
            "ean8",
            "gtin",
            "upc",
            "sku",
            "ref",
            "ref article",
            "reference",
            "reference article",
            "code article",
            "code produit",
            "id article",
            "article code",
            "item code",
            "product code",
            "codigo",
            "artikelnummer",
            "n article",
            "no article",
            "num article",
            "numero article",
            "code interne",
            "id",
        ],
    ),
    (
        Role::CodeSecondaire,
        &[
            "ean fabricant",
            "code fabricant",
            "ref fournisseur",
            "reference fournisseur",
            "code fournisseur",
            "ref fabricant",
            "reference fabricant",
            "ancien code",
            "ancienne reference",
            "supplier code",
            "supplier ref",
            "manufacturer code",
            "mpn",
        ],
    ),
    (
        Role::Nom,
        &[
            "nom",
            "designation",
            "libelle",
            "article",
            "produit",
            "nom article",
            "nom produit",
            "intitule",
            "denomination",
            "name",
            "product",
            "product name",
            "item",
            "item name",
            "titre",
            "title",
            "nombre",
            "producto",
            "bezeichnung",
            "artikel",
            "libelle article",
            "designation article",
            "objet",
            "materiel",
            "piece",
        ],
    ),
    (
        Role::Description,
        &[
            "description",
            "descriptif",
            "details",
            "detail",
            "commentaire",
            "commentaires",
            "remarque",
            "remarques",
            "notes",
            "note",
            "observation",
            "observations",
            "info",
            "informations",
            "beschreibung",
            "descripcion",
        ],
    ),
    (
        Role::Categorie,
        &[
            "categorie",
            "category",
            "famille",
            "sous famille",
            "groupe",
            "type",
            "type article",
            "classe",
            "rayon",
            "gamme",
            "rubrique",
            "nature",
            "categoria",
            "kategorie",
            "genre",
        ],
    ),
    (
        Role::Emplacement,
        &[
            "emplacement",
            "localisation",
            "lieu",
            "lieu de stockage",
            "stockage",
            "etagere",
            "casier",
            "bac",
            "travee",
            "shelf",
            "allee",
            "zone",
            "location",
            "position",
            "depot",
            "entrepot",
            "magasin",
            "rangement",
            "ubicacion",
            "lagerort",
            "lagerplatz",
            "adresse stock",
            "armoire",
            "tiroir",
        ],
    ),
    (
        Role::Quantite,
        &[
            "quantite",
            "qte",
            "qty",
            "quantity",
            "stock",
            "en stock",
            "stock actuel",
            "stock reel",
            "quantite en stock",
            "qte stock",
            "nb",
            "nombre",
            "disponible",
            "dispo",
            "inventaire",
            "qte inventaire",
            "cantidad",
            "menge",
            "bestand",
            "unites",
            "pieces",
            "nb pieces",
            "quantite disponible",
            "on hand",
            "qte reelle",
        ],
    ),
    (
        Role::Unite,
        &[
            "unite",
            "unit",
            "uom",
            "unite de mesure",
            "u",
            "unidad",
            "einheit",
            "conditionnement",
        ],
    ),
    (
        Role::SeuilMin,
        &[
            "seuil",
            "seuil min",
            "seuil minimum",
            "seuil alerte",
            "seuil d alerte",
            "stock min",
            "stock minimum",
            "stock mini",
            "minimum",
            "mini",
            "min",
            "alerte",
            "stock alerte",
            "stock de securite",
            "point de commande",
            "reappro",
            "seuil reappro",
            "reorder point",
            "min stock",
            "mindestbestand",
        ],
    ),
    (
        Role::PrixAchat,
        &[
            "prix",
            "prix achat",
            "prix d achat",
            "prix unitaire",
            "pu",
            "pu ht",
            "pa",
            "pa ht",
            "cout",
            "cout unitaire",
            "price",
            "unit price",
            "cost",
            "unit cost",
            "prix ht",
            "tarif",
            "valeur unitaire",
            "precio",
            "preis",
            "prix achat ht",
            "cump",
            "pmp",
        ],
    ),
];

/// Titres de colonnes à garder comme champs personnalisés (jamais devinés autrement).
const TITRES_CHAMPS: &[&str] = &[
    "fournisseur",
    "marque",
    "fabricant",
    "couleur",
    "taille",
    "modele",
    "matiere",
    "poids",
    "dimension",
    "dimensions",
    "supplier",
    "vendor",
    "brand",
    "color",
    "colour",
    "size",
    "model",
    "numero de serie",
    "n serie",
    "serie",
    "garantie",
    "date d achat",
    "peremption",
    "dlc",
    "dluo",
    "date limite",
    "lot fabrication",
    "proveedor",
    "marca",
    "lieferant",
    "marke",
];

/// Vrai si le titre désigne un champ personnalisé connu (Fournisseur, Marque…).
fn titre_de_champ(titre: &str) -> bool {
    let t = normaliser(titre);
    !t.is_empty()
        && TITRES_CHAMPS
            .iter()
            .any(|m| t == *m || t.starts_with(&format!("{m} ")))
}

/// Unités reconnues dans les cellules (« 12 pcs ») ou dans une colonne « Unité ».
const UNITES: &[(&str, &str)] = &[
    ("pcs", "pièce"),
    ("pc", "pièce"),
    ("pce", "pièce"),
    ("pces", "pièce"),
    ("piece", "pièce"),
    ("pieces", "pièce"),
    ("u", "pièce"),
    ("un", "pièce"),
    ("unite", "pièce"),
    ("unites", "pièce"),
    ("ex", "pièce"),
    ("kg", "kg"),
    ("kgs", "kg"),
    ("g", "g"),
    ("gr", "g"),
    ("m", "m"),
    ("ml", "m"),
    ("metre", "m"),
    ("metres", "m"),
    ("cm", "cm"),
    ("mm", "mm"),
    ("m2", "m²"),
    ("l", "L"),
    ("litre", "L"),
    ("litres", "L"),
    ("cl", "cL"),
    ("boite", "boîte"),
    ("boites", "boîte"),
    ("bte", "boîte"),
    ("lot", "lot"),
    ("lots", "lot"),
    ("paire", "paire"),
    ("paires", "paire"),
    ("rouleau", "rouleau"),
    ("rouleaux", "rouleau"),
    ("carton", "carton"),
    ("cartons", "carton"),
    ("sac", "sac"),
    ("sacs", "sac"),
    ("bidon", "bidon"),
    ("flacon", "flacon"),
    ("tube", "tube"),
    ("pack", "pack"),
    ("palette", "palette"),
];

fn unite_connue(mot: &str) -> Option<&'static str> {
    let n = normaliser(mot);
    UNITES.iter().find(|(k, _)| *k == n).map(|(_, v)| *v)
}

/// Score du titre d'une colonne pour un rôle (0 à 100).
fn score_titre(titre: &str, role: Role) -> u32 {
    let t = normaliser(titre);
    if t.is_empty() {
        return 0;
    }
    let Some((_, mots)) = TITRES.iter().find(|(r, _)| *r == role) else {
        return 0;
    };
    let mut meilleur = 0;
    for m in mots.iter() {
        if t == *m {
            return 100;
        }
        // Le titre contient l'expression (mot entier), ex. « qté en stock ».
        let contient = format!(" {t} ").contains(&format!(" {m} "));
        if contient {
            // Une expression longue est plus parlante qu'un mot isolé.
            meilleur = meilleur.max(55 + (m.len() as u32).min(20));
        }
    }
    meilleur
}

// ------------------------------------------------------------- Contenu

/// Vrai si le texte est un code EAN / UPC / GTIN valide (clé de contrôle comprise).
pub fn est_ean(s: &str) -> bool {
    let s = s.trim();
    if ![8, 12, 13, 14].contains(&s.len()) || !s.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let chiffres: Vec<u32> = s.bytes().map(|b| (b - b'0') as u32).collect();
    let (corps, cle) = chiffres.split_at(chiffres.len() - 1);
    let somme: u32 = corps
        .iter()
        .rev()
        .enumerate()
        .map(|(i, c)| if i % 2 == 0 { c * 3 } else { *c })
        .sum();
    (10 - somme % 10) % 10 == cle[0]
}

/// Lit un nombre éventuellement suivi d'une unité ou d'une devise :
/// « 12 », « 12,5 kg », « 1 234,50 € », « 3 pcs ». Renvoie (valeur, unité reconnue, devise ?).
pub fn nombre_et_unite(s: &str) -> (Option<f64>, Option<&'static str>, bool) {
    let s = s.trim();
    if s.is_empty() {
        return (None, None, false);
    }
    let devise = s.contains('€')
        || s.contains('$')
        || s.contains('£')
        || normaliser(s)
            .split(' ')
            .any(|m| m == "eur" || m == "euros" || m == "ht" || m == "ttc");
    // Partie numérique en tête (chiffres, espaces, séparateurs, signe).
    let fin = s
        .char_indices()
        .find(|(_, c)| {
            !(c.is_ascii_digit()
                || matches!(c, ' ' | '\u{a0}' | '\u{202f}' | ',' | '.' | '-' | '+'))
        })
        .map(|(i, _)| i)
        .unwrap_or(s.len());
    let (nombre, reste) = s.split_at(fin);
    let valeur = lire_nombre(nombre.trim());
    let reste = reste.trim().trim_start_matches(['€', '$', '£']).trim();
    let unite = if reste.is_empty() {
        None
    } else {
        unite_connue(reste)
    };
    // « 12 pcs » ou « 12 € » sont des nombres ; « 12 rue des lilas » n'en est pas un.
    if valeur.is_some() && (reste.is_empty() || unite.is_some() || devise) {
        (valeur, unite, devise)
    } else {
        (None, None, devise)
    }
}

/// Ressemble à un emplacement : « Étagère 3 », « Bac 12 », « A1 », « B-03-2 », « Réserve ».
fn ressemble_emplacement(s: &str) -> bool {
    let n = normaliser(s);
    const MOTS: [&str; 16] = [
        "etagere",
        "bac",
        "casier",
        "allee",
        "zone",
        "reserve",
        "armoire",
        "tiroir",
        "palette",
        "rack",
        "rayonnage",
        "travee",
        "niveau",
        "magasin",
        "entrepot",
        "local",
    ];
    if n.split(' ').any(|m| MOTS.contains(&m)) {
        return true;
    }
    // Code d'emplacement : 1 ou 2 lettres puis chiffres, éventuellement par blocs.
    let compact: String = s
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '.' | '/'))
        .collect();
    let lettres = compact
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .count();
    (1..=2).contains(&lettres)
        && compact.len() > lettres
        && compact.len() <= 8
        && compact[lettres..].chars().all(|c| c.is_ascii_digit())
}

/// Profil du contenu d'une colonne.
#[derive(Debug, Default)]
struct Profil {
    remplies: usize,
    nombres: f64,
    entiers: f64,
    ean: f64,
    codes: f64,
    uniques: f64,
    distincts: usize,
    longueur: f64,
    lettres: f64,
    avec_unite: f64,
    devise: f64,
    emplacements: f64,
    mots_unite: f64,
}

fn profiler(valeurs: &[&str]) -> Profil {
    let remplies: Vec<&str> = valeurs.iter().copied().filter(|v| !v.is_empty()).collect();
    let n = remplies.len();
    if n == 0 {
        return Profil::default();
    }
    let part =
        |f: &dyn Fn(&str) -> bool| remplies.iter().filter(|v| f(v)).count() as f64 / n as f64;
    let distincts: HashSet<&str> = remplies.iter().copied().collect();
    Profil {
        remplies: n,
        nombres: part(&|v| nombre_et_unite(v).0.is_some()),
        entiers: part(&|v| nombre_et_unite(v).0.is_some_and(|x| x.fract() == 0.0)),
        ean: part(&|v| est_ean(v)),
        codes: part(&|v| {
            !v.contains(' ') && (3..=40).contains(&v.len()) && v.chars().any(|c| c.is_ascii_digit())
        }),
        uniques: distincts.len() as f64 / n as f64,
        distincts: distincts.len(),
        longueur: remplies.iter().map(|v| v.chars().count()).sum::<usize>() as f64 / n as f64,
        lettres: part(&|v| v.chars().filter(|c| c.is_alphabetic()).count() >= 2),
        avec_unite: part(&|v| nombre_et_unite(v).1.is_some()),
        devise: part(&|v| nombre_et_unite(v).2),
        emplacements: part(&|v| ressemble_emplacement(v)),
        mots_unite: part(&|v| unite_connue(v).is_some()),
    }
}

/// Score du contenu pour un rôle, avec l'explication correspondante.
fn score_contenu(role: Role, p: &Profil) -> (i32, Option<String>) {
    let pc = |x: f64| (x * 100.0).round() as i32;
    if p.remplies == 0 {
        return (0, None);
    }
    match role {
        Role::Code | Role::CodeSecondaire => {
            let poids = if role == Role::Code { 1.0 } else { 0.7 };
            if p.ean > 0.5 {
                let s = (p.ean * 70.0 * poids) as i32;
                return (
                    s,
                    Some(format!("{} % de codes-barres EAN valides", pc(p.ean))),
                );
            }
            if p.codes > 0.8 && p.uniques > 0.9 && p.longueur < 25.0 {
                return (
                    (40.0 * poids) as i32,
                    Some("valeurs uniques en forme de références".into()),
                );
            }
            (
                if p.lettres > 0.8 && p.longueur > 15.0 {
                    -30
                } else {
                    0
                },
                None,
            )
        }
        Role::Nom => {
            if p.nombres > 0.5 {
                return (-40, None);
            }
            if p.lettres > 0.8 && (3.0..=80.0).contains(&p.longueur) {
                let s = 20 + (p.uniques * 30.0) as i32;
                return (
                    s,
                    Some(format!("texte, {} % de valeurs différentes", pc(p.uniques))),
                );
            }
            (0, None)
        }
        Role::Description => {
            if p.lettres > 0.8 && p.longueur > 30.0 {
                return (30, Some("textes longs".into()));
            }
            (0, None)
        }
        Role::Categorie => {
            // Il faut assez de lignes, et des valeurs qui se répètent vraiment.
            let peu = p.remplies >= 4
                && p.distincts >= 2
                && p.distincts * 2 <= p.remplies
                && p.distincts <= 60;
            if p.lettres > 0.8 && p.longueur < 30.0 && peu && p.emplacements < 0.5 {
                return (35, Some(format!("{} valeurs qui se répètent", p.distincts)));
            }
            (0, None)
        }
        Role::Emplacement => {
            if p.emplacements > 0.5 {
                return (
                    (p.emplacements * 55.0) as i32,
                    Some("ressemble à des emplacements (Étagère, Bac, A1…)".into()),
                );
            }
            (0, None)
        }
        Role::Quantite => {
            if p.ean > 0.3 || p.devise > 0.3 {
                return (-50, None);
            }
            if p.nombres > 0.8 {
                let s = 25 + (p.entiers * 10.0) as i32 + (p.avec_unite * 20.0) as i32;
                let detail = if p.avec_unite > 0.3 {
                    "nombres avec unité (« 12 pcs »)".to_string()
                } else {
                    format!("{} % de nombres", pc(p.nombres))
                };
                return (s, Some(detail));
            }
            (0, None)
        }
        Role::Unite => {
            if p.mots_unite > 0.6 {
                return (
                    (p.mots_unite * 55.0) as i32,
                    Some("unités (pièce, kg, m…)".into()),
                );
            }
            (0, None)
        }
        Role::SeuilMin => (
            if p.nombres > 0.8 && p.ean < 0.3 {
                10
            } else {
                -20
            },
            None,
        ),
        Role::PrixAchat => {
            if p.ean > 0.3 {
                return (-50, None);
            }
            if p.nombres > 0.8 {
                let s = 10 + (p.devise * 45.0) as i32 + ((1.0 - p.entiers) * 15.0) as i32;
                let detail = if p.devise > 0.3 {
                    "montants (€)"
                } else {
                    "nombres décimaux"
                };
                return (s, Some(detail.into()));
            }
            (0, None)
        }
        Role::Champ | Role::Ignorer => (0, None),
    }
}

// ---------------------------------------------------------------- Analyse

/// Une colonne analysée.
#[derive(Debug, Clone, Serialize)]
pub struct Colonne {
    pub index: usize,
    /// Lettre Excel (A, B… AA).
    pub lettre: String,
    pub titre: String,
    pub role: Role,
    /// 0 à 100.
    pub confiance: u8,
    pub explication: String,
    pub exemples: Vec<String>,
}

/// Résultat de l'analyse d'une feuille.
#[derive(Debug, Clone, Serialize)]
pub struct Analyse {
    pub feuille: String,
    /// Indice de la ligne des titres (0 = première ligne), ou rien s'il n'y en a pas.
    pub ligne_titres: Option<usize>,
    pub colonnes: Vec<Colonne>,
    /// Nombre d'articles détectés.
    pub nb_articles: usize,
    /// Lignes ignorées (vides, totaux, titres répétés).
    pub lignes_ignorees: usize,
    pub mode_suggere: ModeQuantite,
    pub avertissements: Vec<String>,
}

/// Lettre de colonne façon tableur.
pub fn lettre_colonne(mut i: usize) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, (b'A' + (i % 26) as u8) as char);
        if i < 26 {
            break;
        }
        i = i / 26 - 1;
    }
    s
}

/// Nombre de titres reconnus dans une ligne.
fn titres_reconnus(ligne: &[String]) -> usize {
    ligne
        .iter()
        .filter(|c| TITRES.iter().any(|(r, _)| score_titre(c, *r) >= 70))
        .count()
}

/// Trouve la ligne des titres parmi les premières lignes.
pub fn trouver_ligne_titres(lignes: &[Vec<String>]) -> Option<usize> {
    let mut meilleure: Option<(usize, i32)> = None;
    for (i, l) in lignes.iter().enumerate().take(LIGNES_ENTETE) {
        let remplies = l.iter().filter(|c| !c.is_empty()).count();
        if remplies < 2 {
            continue;
        }
        let reconnus = titres_reconnus(l) as i32;
        let nombres = l.iter().filter(|c| nombre_et_unite(c).0.is_some()).count() as i32;
        let textes = remplies as i32 - nombres;
        let score = reconnus * 10 + textes * 2 - nombres * 4;
        if reconnus > 0 && meilleure.is_none_or(|(_, s)| score > s) {
            meilleure = Some((i, score));
        }
    }
    if let Some((i, _)) = meilleure {
        return Some(i);
    }
    // Titres inconnus : première ligne entièrement textuelle suivie de lignes contenant des nombres.
    let premiere = lignes
        .iter()
        .position(|l| l.iter().filter(|c| !c.is_empty()).count() >= 2)?;
    let l = &lignes[premiere];
    let tout_texte = l
        .iter()
        .filter(|c| !c.is_empty())
        .all(|c| nombre_et_unite(c).0.is_none());
    let suite_nombres = lignes
        .get(premiere + 1)
        .is_some_and(|s| s.iter().any(|c| nombre_et_unite(c).0.is_some()));
    (tout_texte && suite_nombres).then_some(premiere)
}

/// Une ligne à ignorer : vide, titre répété, ligne de total.
fn ligne_ignoree(l: &[String], titres: Option<&[String]>) -> bool {
    if l.iter().all(|c| c.is_empty()) {
        return true;
    }
    if let Some(t) = titres {
        if l.iter()
            .map(|c| normaliser(c))
            .eq(t.iter().map(|c| normaliser(c)))
        {
            return true;
        }
    }
    let premier = l
        .iter()
        .find(|c| !c.is_empty())
        .map(|c| normaliser(c))
        .unwrap_or_default();
    premier.starts_with("total") || premier.starts_with("sous total") || premier == "somme"
}

/// Lignes de données de la feuille (après les titres, sans les lignes ignorées).
fn lignes_donnees(f: &Feuille, titres: Option<usize>) -> (Vec<&Vec<String>>, usize) {
    let debut = titres.map(|t| t + 1).unwrap_or(0);
    let entete = titres.map(|t| f.lignes[t].as_slice());
    let mut donnees = Vec::new();
    let mut ignorees = 0;
    for l in f.lignes.iter().skip(debut) {
        if ligne_ignoree(l, entete) {
            if l.iter().any(|c| !c.is_empty()) {
                ignorees += 1;
            }
        } else {
            donnees.push(l);
        }
    }
    (donnees, ignorees)
}

/// Analyse une feuille : ligne des titres (devinée si `ligne_titres` vaut `None`) et rôles.
pub fn analyser(f: &Feuille, ligne_titres: Option<Option<usize>>) -> Analyse {
    let titres = match ligne_titres {
        Some(t) => t.filter(|i| *i < f.lignes.len()),
        None => trouver_ligne_titres(&f.lignes),
    };
    let (donnees, ignorees) = lignes_donnees(f, titres);
    let nb_colonnes = f
        .lignes
        .iter()
        .skip(titres.unwrap_or(0))
        .map(|l| l.len())
        .max()
        .unwrap_or(0);
    let titre_de = |i: usize| -> String {
        titres
            .and_then(|t| f.lignes[t].get(i))
            .cloned()
            .unwrap_or_default()
    };
    // Profil de chaque colonne (sur au plus 2 000 lignes).
    let profils: Vec<Profil> = (0..nb_colonnes)
        .map(|i| {
            let valeurs: Vec<&str> = donnees
                .iter()
                .take(2000)
                .map(|l| l.get(i).map(String::as_str).unwrap_or(""))
                .collect();
            profiler(&valeurs)
        })
        .collect();

    // Candidats (colonne, rôle, score, explication), puis attribution gloutonne.
    let mut candidats: Vec<(usize, Role, i32, String)> = Vec::new();
    for (i, p) in profils.iter().enumerate() {
        let titre = titre_de(i);
        if titre_de_champ(&titre) {
            continue; // Fournisseur, Marque… : champ personnalisé
        }
        if p.remplies == 0 {
            // Colonne vide mais titre reconnu (« Désignation » vide d'un bon de
            // livraison) : on garde son rôle, les valeurs actuelles sont conservées.
            for role in Role::UNIQUES {
                let st = score_titre(&titre, role) as i32;
                if st >= 70 {
                    candidats.push((
                        i,
                        role,
                        st - 30,
                        format!("titre « {titre} » reconnu (colonne vide)"),
                    ));
                }
            }
            continue;
        }
        for role in Role::UNIQUES {
            let st = score_titre(&titre, role) as i32;
            let (sc, detail) = score_contenu(role, p);
            let score = st + sc;
            if score < 35 {
                continue;
            }
            let mut raisons = Vec::new();
            if st > 0 {
                raisons.push(format!("titre « {titre} » reconnu"));
            }
            if let Some(d) = detail.filter(|_| sc > 0) {
                raisons.push(d);
            }
            candidats.push((i, role, score, raisons.join(" ; ")));
        }
    }
    candidats.sort_by_key(|c| std::cmp::Reverse(c.2));
    let mut roles: Vec<Option<(Role, i32, String)>> = vec![None; nb_colonnes];
    let mut pris: HashSet<Role> = HashSet::new();
    for (i, role, score, raison) in candidats {
        if roles[i].is_some() || pris.contains(&role) {
            continue;
        }
        pris.insert(role);
        roles[i] = Some((role, score, raison));
    }

    let mut avertissements = Vec::new();
    // Pas de colonne « nom » ni de code : la colonne texte la plus variée, faute de mieux.
    // (Avec une colonne de codes, les articles existants sont retrouvés par leur code :
    // deviner un nom risquerait de les renommer.)
    if !pris.contains(&Role::Nom) && pris.contains(&Role::Code) {
        avertissements.push(
            "Pas de colonne de nom : seuls les articles déjà en stock (retrouvés par leur code) seront mis à jour."
                .to_string(),
        );
    } else if !pris.contains(&Role::Nom) {
        let choix = (0..nb_colonnes)
            .filter(|i| {
                roles[*i].is_none() || roles[*i].as_ref().is_some_and(|r| r.0 == Role::Description)
            })
            .filter(|i| profils[*i].lettres > 0.6)
            .max_by(|a, b| {
                profils[*a]
                    .uniques
                    .partial_cmp(&profils[*b].uniques)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        match choix {
            Some(i) => {
                roles[i] = Some((
                    Role::Nom,
                    40,
                    "colonne de texte la plus variée (à vérifier)".into(),
                ));
                pris.insert(Role::Nom);
            }
            None => avertissements.push(
                "Aucune colonne de nom d'article trouvée : indiquez-la ci-dessous.".to_string(),
            ),
        }
    }
    if !pris.contains(&Role::Quantite) {
        avertissements.push(
            "Aucune colonne de quantité trouvée : les articles seront créés avec un stock de 0."
                .to_string(),
        );
    }

    let colonnes: Vec<Colonne> = (0..nb_colonnes)
        .map(|i| {
            let titre = titre_de(i);
            let exemples: Vec<String> = donnees
                .iter()
                .filter_map(|l| l.get(i).filter(|c| !c.is_empty()).cloned())
                .take(3)
                .collect();
            let (role, confiance, explication) = match roles[i].clone() {
                Some((r, s, e)) => (r, s.clamp(0, 99) as u8, e),
                None if profils[i].remplies == 0 => (Role::Ignorer, 90, "colonne vide".into()),
                None if titre_de_champ(&titre) => {
                    (Role::Champ, 85, format!("champ personnalisé « {titre} »"))
                }
                None if !titre.is_empty() && profils[i].remplies * 3 >= donnees.len().max(1) => (
                    Role::Champ,
                    50,
                    format!("non reconnue : gardée comme champ personnalisé « {titre} »"),
                ),
                None => (Role::Ignorer, 50, "non reconnue".into()),
            };
            Colonne {
                index: i,
                lettre: lettre_colonne(i),
                titre,
                role,
                confiance,
                explication,
                exemples,
            }
        })
        .collect();

    // Quantités « reçues » plutôt que stock : le fichier est une réception.
    let mode_suggere = if colonnes.iter().any(|c| {
        c.role == Role::Quantite && {
            let t = normaliser(&c.titre);
            [
                "recu",
                "recue",
                "recus",
                "recues",
                "reception",
                "livre",
                "livree",
                "livraison",
                "a ajouter",
                "entree",
                "commande",
                "received",
                "receipt",
                "delivered",
                "incoming",
            ]
            .iter()
            .any(|m| t.contains(m))
        }
    }) {
        ModeQuantite::Ajouter
    } else {
        ModeQuantite::Remplacer
    };

    let mut analyse = Analyse {
        feuille: f.nom.clone(),
        ligne_titres: titres,
        colonnes,
        nb_articles: 0,
        lignes_ignorees: ignorees,
        mode_suggere,
        avertissements,
    };
    let roles: Vec<Role> = analyse.colonnes.iter().map(|c| c.role).collect();
    let extraction = extraire(f, titres, &roles);
    analyse.nb_articles = extraction.lignes.len();
    analyse.lignes_ignorees += extraction.ignorees;
    analyse
}

// ------------------------------------------------------------- Extraction

/// Articles extraits du fichier selon les rôles choisis.
#[derive(Debug, Clone, Default)]
pub struct Extraction {
    pub lignes: Vec<LigneImport>,
    /// Lignes sans nom ni code (ignorées).
    pub ignorees: usize,
}

/// Transforme les lignes du fichier en articles à importer.
pub fn extraire(f: &Feuille, ligne_titres: Option<usize>, roles: &[Role]) -> Extraction {
    let (donnees, _) = lignes_donnees(f, ligne_titres);
    let col = |r: Role| roles.iter().position(|x| *x == r);
    let (c_code, c_code2, c_nom, c_desc) = (
        col(Role::Code),
        col(Role::CodeSecondaire),
        col(Role::Nom),
        col(Role::Description),
    );
    let (c_cat, c_empl, c_qte, c_unite) = (
        col(Role::Categorie),
        col(Role::Emplacement),
        col(Role::Quantite),
        col(Role::Unite),
    );
    let (c_seuil, c_prix) = (col(Role::SeuilMin), col(Role::PrixAchat));
    let champs: Vec<(usize, String)> = roles
        .iter()
        .enumerate()
        .filter(|(_, r)| **r == Role::Champ)
        .map(|(i, _)| {
            let titre = ligne_titres
                .and_then(|t| f.lignes[t].get(i))
                .filter(|t| !t.is_empty())
                .cloned()
                .unwrap_or_else(|| format!("Colonne {}", lettre_colonne(i)));
            (i, titre)
        })
        .collect();

    let mut ex = Extraction::default();
    for l in donnees {
        let val = |c: Option<usize>| -> Option<String> {
            c.and_then(|i| l.get(i))
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let code = val(c_code)
            .map(|c| nettoyer_code(&c))
            .filter(|c| !c.is_empty());
        let nom = val(c_nom).unwrap_or_default();
        if nom.is_empty() && code.is_none() {
            ex.ignorees += 1;
            continue;
        }
        let (quantite, unite_qte, _) = val(c_qte)
            .map(|v| nombre_et_unite(&v))
            .unwrap_or((None, None, false));
        let unite = val(c_unite)
            .map(|u| unite_connue(&u).map(str::to_string).unwrap_or(u))
            .or_else(|| unite_qte.map(str::to_string));
        let mut chps: Vec<Champ> = Vec::new();
        for (i, titre) in &champs {
            if let Some(v) = l.get(*i).map(|v| v.trim()).filter(|v| !v.is_empty()) {
                chps.push(Champ {
                    cle: titre.clone(),
                    valeur: v.to_string(),
                });
            }
        }
        ex.lignes.push(LigneImport {
            code,
            nom,
            description: val(c_desc),
            categorie: val(c_cat),
            emplacement: val(c_empl),
            unite,
            quantite: quantite.map(|q| q.max(0.0)),
            seuil: val(c_seuil)
                .and_then(|v| nombre_et_unite(&v).0)
                .map(|q| q.max(0.0)),
            prix: val(c_prix)
                .and_then(|v| nombre_et_unite(&v).0)
                .filter(|p| *p >= 0.0),
            codes: val(c_code2)
                .map(|c| nettoyer_code(&c))
                .filter(|c| !c.is_empty())
                .map(|c| vec![c]),
            champs: (!chps.is_empty()).then_some(chps),
        });
    }
    ex
}

/// Choisit la feuille la plus probable (la plus remplie, avec des titres reconnus).
pub fn meilleure_feuille(feuilles: &[Feuille]) -> usize {
    feuilles
        .iter()
        .enumerate()
        .max_by_key(|(_, f)| {
            let titres = trouver_ligne_titres(&f.lignes)
                .map(|t| titres_reconnus(&f.lignes[t]))
                .unwrap_or(0);
            let remplies = f
                .lignes
                .iter()
                .filter(|l| l.iter().any(|c| !c.is_empty()))
                .count();
            (titres.min(4), remplies)
        })
        .map(|(i, _)| i)
        .unwrap_or(0)
}
