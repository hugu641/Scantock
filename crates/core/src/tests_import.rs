//! Tests de l'assistant d'import sur des fichiers réalistes (mal rangés).

use crate::echanges::ModeQuantite;
use crate::import_fichier::*;
use crate::modeles::FiltreProduits;
use crate::Base;

/// Fabrique un vrai fichier Excel (.xlsx) à partir de lignes de cellules.
fn xlsx(feuilles: &[(&str, &[&[&str]])]) -> Vec<u8> {
    let mut classeur = rust_xlsxwriter::Workbook::new();
    for (nom, lignes) in feuilles {
        let f = classeur.add_worksheet();
        f.set_name(*nom).expect("nom");
        for (r, l) in lignes.iter().enumerate() {
            for (c, v) in l.iter().enumerate() {
                // Les nombres sont écrits comme des nombres, comme dans un vrai fichier.
                match v.parse::<f64>() {
                    Ok(n) if !v.is_empty() && !v.starts_with('0') => {
                        f.write_number(r as u32, c as u16, n).expect("nombre");
                    }
                    _ => {
                        f.write_string(r as u32, c as u16, *v).expect("texte");
                    }
                }
            }
        }
    }
    classeur.save_to_buffer().expect("xlsx")
}

fn role(a: &Analyse, titre: &str) -> Role {
    a.colonnes
        .iter()
        .find(|c| c.titre == titre)
        .map(|c| c.role)
        .unwrap_or(Role::Ignorer)
}

#[test]
fn excel_avec_titre_total_et_colonnes_francaises() {
    let octets = xlsx(&[
        ("Notes", &[&["Brouillon"]]),
        (
            "Inventaire",
            &[
                &["ATELIER MOREAU — Inventaire du 12/03"],
                &[""],
                &[
                    "Réf.",
                    "Désignation",
                    "Famille",
                    "Qté",
                    "PU HT",
                    "Emplacement",
                    "Fournisseur",
                ],
                &[
                    "3017620422003",
                    "Vis inox 4x40 (boîte 200)",
                    "Visserie",
                    "14",
                    "12.9",
                    "Étagère A",
                    "Würth",
                ],
                &[
                    "4006209012352",
                    "Chevilles nylon 8 mm",
                    "Visserie",
                    "3",
                    "6.5",
                    "Étagère A",
                    "Fischer",
                ],
                &[
                    "5449000000996",
                    "Câble 3G2,5",
                    "Électricité",
                    "185.5",
                    "1.12",
                    "Réserve",
                    "Rexel",
                ],
                &[
                    "3760123450011",
                    "Disjoncteur 16 A",
                    "Électricité",
                    "22",
                    "8.4",
                    "Bac 3",
                    "Rexel",
                ],
                &[""],
                &["TOTAL", "", "", "224.5", "", "", ""],
            ],
        ),
    ]);
    let feuilles = lire_classeur(&octets, "inventaire.xlsx").expect("lecture");
    assert_eq!(feuilles.len(), 2);
    let i = meilleure_feuille(&feuilles);
    assert_eq!(feuilles[i].nom, "Inventaire");
    let a = analyser(&feuilles[i], None);
    assert_eq!(a.ligne_titres, Some(2), "{a:#?}");
    assert_eq!(role(&a, "Réf."), Role::Code);
    assert_eq!(role(&a, "Désignation"), Role::Nom);
    assert_eq!(role(&a, "Famille"), Role::Categorie);
    assert_eq!(role(&a, "Qté"), Role::Quantite);
    assert_eq!(role(&a, "PU HT"), Role::PrixAchat);
    assert_eq!(role(&a, "Emplacement"), Role::Emplacement);
    assert_eq!(role(&a, "Fournisseur"), Role::Champ);
    assert_eq!(a.nb_articles, 4, "la ligne TOTAL est ignorée");
    let roles: Vec<Role> = a.colonnes.iter().map(|c| c.role).collect();
    let ex = extraire(&feuilles[i], a.ligne_titres, &roles);
    let cable = &ex.lignes[2];
    assert_eq!(cable.code.as_deref(), Some("5449000000996"));
    assert_eq!(cable.quantite, Some(185.5));
    assert_eq!(
        cable.champs.as_ref().map(|c| c[0].valeur.as_str()),
        Some("Rexel")
    );
}

#[test]
fn csv_ansi_sans_titres_avec_unites_et_euros() {
    // Fichier « CSV (séparateur ;) » d'Excel en Windows-1252, sans ligne de titres.
    let texte = "3017620422003;Gants nitrile T9;12 pcs;2,75 \u{80}\n\
                 4006209012345;Ruban isolant;3 rouleaux;1 234,50 \u{80}\n\
                 4006209012352;Colle bois 750 g;1,5 kg;9,90 \u{80}\n";
    let octets: Vec<u8> = texte
        .chars()
        .map(|c| if c == '\u{80}' { 0x80 } else { c as u8 })
        .collect();
    let feuilles = lire_classeur(&octets, "stock.csv").expect("lecture");
    let a = analyser(&feuilles[0], None);
    assert_eq!(a.ligne_titres, None, "pas de ligne de titres");
    let roles: Vec<Role> = a.colonnes.iter().map(|c| c.role).collect();
    assert_eq!(roles[0], Role::Code, "{a:#?}");
    assert_eq!(roles[1], Role::Nom);
    assert_eq!(roles[2], Role::Quantite);
    assert_eq!(roles[3], Role::PrixAchat);
    let ex = extraire(&feuilles[0], a.ligne_titres, &roles);
    assert_eq!(ex.lignes.len(), 3);
    assert_eq!(ex.lignes[0].quantite, Some(12.0));
    assert_eq!(ex.lignes[0].unite.as_deref(), Some("pièce"));
    assert_eq!(ex.lignes[1].unite.as_deref(), Some("rouleau"));
    assert_eq!(ex.lignes[1].prix, Some(1234.5));
    assert_eq!(ex.lignes[2].quantite, Some(1.5));
    assert_eq!(ex.lignes[2].unite.as_deref(), Some("kg"));
}

#[test]
fn tableau_en_anglais_et_mode_reception() {
    let csv = "SKU,Item name,Category,Qty received,Unit,Min stock,Location\n\
               AB-100,Hammer,Tools,5,pcs,2,A1\n\
               AB-101,Screwdriver set,Tools,10,pcs,3,A2\n\
               AB-200,Paint white 10L,Paint,4,L,1,B-03\n";
    let f = lire_classeur(csv.as_bytes(), "export.csv").expect("lecture");
    let a = analyser(&f[0], None);
    assert_eq!(role(&a, "SKU"), Role::Code);
    assert_eq!(role(&a, "Item name"), Role::Nom);
    assert_eq!(role(&a, "Category"), Role::Categorie);
    assert_eq!(role(&a, "Qty received"), Role::Quantite);
    assert_eq!(role(&a, "Unit"), Role::Unite);
    assert_eq!(role(&a, "Min stock"), Role::SeuilMin);
    assert_eq!(role(&a, "Location"), Role::Emplacement);
    assert_eq!(
        a.mode_suggere,
        ModeQuantite::Ajouter,
        "« received » : quantités reçues"
    );
}

#[test]
fn outils() {
    assert!(est_ean("3017620422003"));
    assert!(!est_ean("3017620422004"));
    assert!(est_ean("96385074"));
    assert_eq!(
        nombre_et_unite("12 pcs"),
        (Some(12.0), Some("pièce"), false)
    );
    assert_eq!(nombre_et_unite("1 234,50 €").0, Some(1234.5));
    assert_eq!(nombre_et_unite("12 rue des Lilas").0, None);
    assert_eq!(lettre_colonne(0), "A");
    assert_eq!(lettre_colonne(27), "AB");
}

#[tokio::test]
async fn import_complet_remplacer_puis_ajouter() {
    let b = Base::en_memoire().await.expect("base");
    let f = Feuille {
        nom: "Feuille1".into(),
        lignes: vec![
            vec![
                "Code".into(),
                "Nom".into(),
                "Stock".into(),
                "Fournisseur".into(),
            ],
            vec!["A1".into(), "Vis".into(), "10".into(), "Würth".into()],
            vec!["A2".into(), "Écrous".into(), "4".into(), "".into()],
        ],
    };
    let a = analyser(&f, None);
    let roles: Vec<Role> = a.colonnes.iter().map(|c| c.role).collect();
    let r = b
        .importer_lignes(
            extraire(&f, a.ligne_titres, &roles).lignes,
            ModeQuantite::Remplacer,
            None,
        )
        .await
        .expect("import");
    assert_eq!((r.crees, r.modifies), (2, 0), "{:?}", r.erreurs);
    // Réception : les quantités s'ajoutent ; les champs existants sont conservés.
    let reception = Feuille {
        nom: "Livraison".into(),
        lignes: vec![
            vec![
                "Code".into(),
                "Désignation".into(),
                "Qté reçue".into(),
                "Marque".into(),
            ],
            vec!["A1".into(), "".into(), "5".into(), "Inox+".into()],
        ],
    };
    let a = analyser(&reception, None);
    assert_eq!(a.mode_suggere, ModeQuantite::Ajouter);
    let roles: Vec<Role> = a.colonnes.iter().map(|c| c.role).collect();
    let r = b
        .importer_lignes(
            extraire(&reception, a.ligne_titres, &roles).lignes,
            ModeQuantite::Ajouter,
            None,
        )
        .await
        .expect("import");
    assert_eq!(r.modifies, 1, "{:?}", r.erreurs);
    let vis = b
        .produit_par_code("A1")
        .await
        .expect("lecture")
        .expect("existe");
    assert_eq!(vis.quantite, 15.0);
    assert_eq!(vis.nom, "Vis");
    assert_eq!(
        vis.champs.len(),
        2,
        "Fournisseur conservé, Marque ajoutée : {:?}",
        vis.champs
    );
    assert_eq!(
        b.produits(&FiltreProduits::default())
            .await
            .expect("liste")
            .len(),
        2
    );
}

/// Fabrique un document Word (.docx) minimal contenant un titre et un tableau.
fn docx(lignes: &[&[&str]]) -> Vec<u8> {
    use std::io::Write;
    let mut corps = String::from(
        "<w:document xmlns:w=\"x\"><w:body><w:p><w:r><w:t>Bon de livraison n° 42</w:t></w:r></w:p><w:tbl>",
    );
    for l in lignes {
        corps.push_str("<w:tr>");
        for c in *l {
            corps.push_str(&format!(
                "<w:tc><w:p><w:r><w:t>{c}</w:t></w:r></w:p></w:tc>"
            ));
        }
        corps.push_str("</w:tr>");
    }
    corps.push_str("</w:tbl></w:body></w:document>");
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("[Content_Types].xml", options).unwrap();
    zip.write_all(b"<Types/>").unwrap();
    zip.start_file("word/document.xml", options).unwrap();
    zip.write_all(corps.as_bytes()).unwrap();
    zip.finish().unwrap().into_inner()
}

#[test]
fn tableau_d_un_document_word() {
    let octets = docx(&[
        &["Référence", "Désignation", "Qté livrée"],
        &["3245678901238", "Disjoncteur 16A", "10"],
        &["3245678901245", "Interrupteur va-et-vient", "25"],
    ]);
    let feuilles = lire_classeur(&octets, "bon.docx").expect("lecture");
    assert_eq!(feuilles.len(), 1);
    let a = analyser(&feuilles[0], None);
    assert_eq!(a.ligne_titres, Some(1));
    assert_eq!(role(&a, "Désignation"), Role::Nom);
    assert_eq!(role(&a, "Qté livrée"), Role::Quantite);
    let roles: Vec<Role> = a.colonnes.iter().map(|c| c.role).collect();
    let e = extraire(&feuilles[0], a.ligne_titres, &roles);
    assert_eq!(e.lignes.len(), 2);
    assert_eq!(e.lignes[1].nom, "Interrupteur va-et-vient");
    assert_eq!(e.lignes[1].quantite, Some(25.0));
}

#[test]
fn feuille_aux_titres_de_l_ia() {
    // Colonnes produites par la lecture IA (voir le serveur).
    let f = Feuille {
        nom: "IA".into(),
        lignes: vec![
            [
                "Code",
                "Désignation",
                "Quantité",
                "Unité",
                "Catégorie",
                "Emplacement",
                "Prix d'achat",
            ]
            .map(String::from)
            .to_vec(),
            [
                "",
                "Gaine ICTA 20 mm",
                "3",
                "rouleau",
                "Électricité",
                "",
                "24.5",
            ]
            .map(String::from)
            .to_vec(),
            [
                "4012345678901",
                "Cheville 8 mm",
                "100",
                "pièce",
                "Visserie",
                "A2",
                "",
            ]
            .map(String::from)
            .to_vec(),
        ],
    };
    let a = analyser(&f, None);
    for (titre, attendu) in [
        ("Code", Role::Code),
        ("Désignation", Role::Nom),
        ("Quantité", Role::Quantite),
        ("Unité", Role::Unite),
        ("Catégorie", Role::Categorie),
        ("Emplacement", Role::Emplacement),
        ("Prix d'achat", Role::PrixAchat),
    ] {
        assert_eq!(role(&a, titre), attendu, "{titre}");
    }
}
