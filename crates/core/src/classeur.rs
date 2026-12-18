//! Écriture d'un classeur Excel (.xlsx) sans dépendance lourde : quelques fichiers
//! XML rangés dans une archive ZIP. Titres en gras sur fond coloré, première ligne
//! figée, filtres automatiques, largeurs de colonnes, nombres et montants en vrais
//! nombres (calculables dans Excel / LibreOffice).

use std::io::Write as _;

use zip::write::SimpleFileOptions;

use crate::erreur::{Erreur, Resultat};

/// Contenu d'une cellule.
#[derive(Debug, Clone, PartialEq)]
pub enum Cellule {
    Vide,
    Texte(String),
    Nombre(f64),
    /// Montant affiché avec deux décimales et le symbole de la devise.
    Montant(f64),
    /// Texte en gras (titres du résumé).
    Gras(String),
}

impl From<&str> for Cellule {
    fn from(s: &str) -> Self {
        Cellule::Texte(s.to_string())
    }
}

impl From<String> for Cellule {
    fn from(s: String) -> Self {
        Cellule::Texte(s)
    }
}

impl From<f64> for Cellule {
    fn from(v: f64) -> Self {
        Cellule::Nombre(v)
    }
}

/// Une feuille du classeur.
#[derive(Debug, Clone, Default)]
pub struct Feuille {
    pub nom: String,
    /// Titres des colonnes (ligne 1, en gras, figée, avec filtres). Vide : pas de titres.
    pub titres: Vec<String>,
    pub lignes: Vec<Vec<Cellule>>,
    /// Largeur des colonnes (en caractères) ; calculée si vide.
    pub largeurs: Vec<f64>,
}

/// Échappe un texte pour le XML (et retire les caractères de contrôle interdits).
fn xml(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\t' | '\n' | '\r' => o.push(c),
            c if (c as u32) < 0x20 => {}
            c => o.push(c),
        }
    }
    o
}

/// Nom de colonne Excel : 0 → A, 25 → Z, 26 → AA…
fn colonne(mut i: usize) -> String {
    let mut s = Vec::new();
    loop {
        s.push(b'A' + (i % 26) as u8);
        if i < 26 {
            break;
        }
        i = i / 26 - 1;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

/// Nom de feuille valide (31 caractères, sans `[]:*?/\`).
fn nom_feuille(nom: &str) -> String {
    let n: String = nom
        .chars()
        .filter(|c| !"[]:*?/\\".contains(*c))
        .take(31)
        .collect();
    if n.trim().is_empty() {
        "Feuille".into()
    } else {
        n
    }
}

fn largeur_texte(c: &Cellule) -> usize {
    match c {
        Cellule::Vide => 0,
        Cellule::Texte(t) | Cellule::Gras(t) => t.chars().count(),
        Cellule::Nombre(v) | Cellule::Montant(v) => format!("{v:.2}").len() + 2,
    }
}

fn xml_feuille(f: &Feuille) -> String {
    let nb_colonnes = f
        .lignes
        .iter()
        .map(Vec::len)
        .chain([f.titres.len()])
        .max()
        .unwrap_or(0);
    let mut largeurs = f.largeurs.clone();
    if largeurs.is_empty() {
        largeurs = (0..nb_colonnes)
            .map(|i| {
                let max = f
                    .lignes
                    .iter()
                    .take(500)
                    .filter_map(|l| l.get(i))
                    .map(largeur_texte)
                    .chain(f.titres.get(i).map(|t| t.chars().count() + 3))
                    .max()
                    .unwrap_or(8);
                (max as f64 + 2.0).clamp(8.0, 60.0)
            })
            .collect();
    }
    let mut x = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">",
    );
    if !f.titres.is_empty() {
        x.push_str(
            "<sheetViews><sheetView workbookViewId=\"0\"><pane ySplit=\"1\" topLeftCell=\"A2\" \
             activePane=\"bottomLeft\" state=\"frozen\"/></sheetView></sheetViews>",
        );
    }
    if !largeurs.is_empty() {
        x.push_str("<cols>");
        for (i, l) in largeurs.iter().enumerate() {
            x.push_str(&format!(
                "<col min=\"{n}\" max=\"{n}\" width=\"{l:.1}\" customWidth=\"1\"/>",
                n = i + 1
            ));
        }
        x.push_str("</cols>");
    }
    x.push_str("<sheetData>");
    let mut numero = 0;
    let mut ligne = |cellules: &[Cellule], titre: bool, x: &mut String| {
        numero += 1;
        x.push_str(&format!("<row r=\"{numero}\">"));
        for (i, c) in cellules.iter().enumerate() {
            let reference = format!("{}{numero}", colonne(i));
            match c {
                Cellule::Vide => {}
                Cellule::Texte(t) | Cellule::Gras(t) => {
                    let style = if titre {
                        1
                    } else if matches!(c, Cellule::Gras(_)) {
                        4
                    } else {
                        0
                    };
                    x.push_str(&format!(
                        "<c r=\"{reference}\" t=\"inlineStr\" s=\"{style}\"><is><t xml:space=\"preserve\">{}</t></is></c>",
                        xml(t)
                    ));
                }
                Cellule::Nombre(v) if v.is_finite() => {
                    x.push_str(&format!("<c r=\"{reference}\" s=\"2\"><v>{v}</v></c>"));
                }
                Cellule::Montant(v) if v.is_finite() => {
                    x.push_str(&format!("<c r=\"{reference}\" s=\"3\"><v>{v}</v></c>"));
                }
                _ => {}
            }
        }
        x.push_str("</row>");
    };
    if !f.titres.is_empty() {
        let titres: Vec<Cellule> = f.titres.iter().map(|t| Cellule::Texte(t.clone())).collect();
        ligne(&titres, true, &mut x);
    }
    for l in &f.lignes {
        ligne(l, false, &mut x);
    }
    x.push_str("</sheetData>");
    if !f.titres.is_empty() && nb_colonnes > 0 {
        x.push_str(&format!(
            "<autoFilter ref=\"A1:{}{}\"/>",
            colonne(nb_colonnes - 1),
            f.lignes.len() + 1
        ));
    }
    x.push_str("</worksheet>");
    x
}

/// Écrit le classeur et renvoie les octets du fichier .xlsx.
pub fn ecrire_xlsx(feuilles: &[Feuille], devise: &str) -> Resultat<Vec<u8>> {
    let erreur = |e: &dyn std::fmt::Display| Erreur::Interne(format!("écriture Excel : {e}"));
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut fichier = |nom: &str, contenu: &str| -> Resultat<()> {
        zip.start_file(nom, options).map_err(|e| erreur(&e))?;
        zip.write_all(contenu.as_bytes()).map_err(|e| erreur(&e))
    };
    let n = feuilles.len().max(1);
    let mut types = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
         <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
         <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
         <Override PartName=\"/xl/workbook.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml\"/>\
         <Override PartName=\"/xl/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml\"/>",
    );
    for i in 1..=n {
        types.push_str(&format!(
            "<Override PartName=\"/xl/worksheets/sheet{i}.xml\" \
             ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>"
        ));
    }
    types.push_str("</Types>");
    fichier("[Content_Types].xml", &types)?;
    fichier(
        "_rels/.rels",
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
         <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"xl/workbook.xml\"/>\
         </Relationships>",
    )?;
    let mut classeur = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" \
         xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets>",
    );
    let mut liens = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
         <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">",
    );
    let mut noms: Vec<String> = vec![];
    for (i, f) in feuilles.iter().enumerate() {
        let mut nom = nom_feuille(&f.nom);
        while noms.contains(&nom) {
            nom = nom_feuille(&format!("{nom} {}", i + 1));
        }
        noms.push(nom.clone());
        classeur.push_str(&format!(
            "<sheet name=\"{}\" sheetId=\"{}\" r:id=\"rId{}\"/>",
            xml(&nom),
            i + 1,
            i + 1
        ));
        liens.push_str(&format!(
            "<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet{}.xml\"/>",
            i + 1,
            i + 1
        ));
    }
    liens.push_str(&format!(
        "<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/></Relationships>",
        n + 1
    ));
    classeur.push_str("</sheets></workbook>");
    fichier("xl/workbook.xml", &classeur)?;
    fichier("xl/_rels/workbook.xml.rels", &liens)?;
    // Styles : 0 normal, 1 titre de colonne, 2 nombre, 3 montant, 4 gras.
    let format_montant = xml(&format!(
        "#,##0.00\\ \"{}\"",
        devise.replace('"', "").chars().take(8).collect::<String>()
    ));
    fichier(
        "xl/styles.xml",
        &format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
             <styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
             <numFmts count=\"2\"><numFmt numFmtId=\"164\" formatCode=\"{}\"/><numFmt numFmtId=\"165\" formatCode=\"#,##0.###\"/></numFmts>\
             <fonts count=\"3\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font>\
             <font><b/><sz val=\"11\"/><color rgb=\"FFFFFFFF\"/><name val=\"Calibri\"/></font>\
             <font><b/><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts>\
             <fills count=\"3\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill>\
             <fill><patternFill patternType=\"solid\"><fgColor rgb=\"FF0F766E\"/><bgColor indexed=\"64\"/></patternFill></fill></fills>\
             <borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders>\
             <cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>\
             <cellXfs count=\"5\">\
             <xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/>\
             <xf numFmtId=\"0\" fontId=\"1\" fillId=\"2\" borderId=\"0\" xfId=\"0\" applyFont=\"1\" applyFill=\"1\"/>\
             <xf numFmtId=\"165\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\"/>\
             <xf numFmtId=\"164\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\"/>\
             <xf numFmtId=\"0\" fontId=\"2\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyFont=\"1\"/>\
             </cellXfs><cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles>\
             </styleSheet>",
            format_montant
        ),
    )?;
    if feuilles.is_empty() {
        fichier(
            "xl/worksheets/sheet1.xml",
            &xml_feuille(&Feuille::default()),
        )?;
    }
    for (i, f) in feuilles.iter().enumerate() {
        fichier(
            &format!("xl/worksheets/sheet{}.xml", i + 1),
            &xml_feuille(f),
        )?;
    }
    let curseur = zip.finish().map_err(|e| erreur(&e))?;
    Ok(curseur.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colonnes_et_echappement() {
        assert_eq!(colonne(0), "A");
        assert_eq!(colonne(25), "Z");
        assert_eq!(colonne(26), "AA");
        assert_eq!(colonne(27), "AB");
        assert_eq!(xml("a<b & \"c\"\u{1}"), "a&lt;b &amp; &quot;c&quot;");
        assert_eq!(nom_feuille("Stock [2026]/A"), "Stock 2026A");
    }

    /// Chaque fichier XML du classeur doit être bien formé (sinon Excel le dit « endommagé »).
    #[test]
    fn classeur_bien_forme() {
        let f = Feuille {
            nom: "Articles".into(),
            titres: vec!["Nom".into(), "Prix".into()],
            lignes: vec![vec![
                Cellule::Texte("Plaque \"noir/blanc\" <1,5 mm> & co".into()),
                Cellule::Montant(3.2),
            ]],
            largeurs: vec![],
        };
        let octets = ecrire_xlsx(&[f.clone(), f], "€\"").expect("xlsx");
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(octets)).expect("zip");
        for i in 0..z.len() {
            let mut fichier = z.by_index(i).expect("entrée");
            let mut texte = String::new();
            std::io::Read::read_to_string(&mut fichier, &mut texte).expect("utf8");
            let mut lecteur = quick_xml::Reader::from_str(&texte);
            loop {
                match lecteur.read_event() {
                    Ok(quick_xml::events::Event::Eof) => break,
                    Ok(quick_xml::events::Event::Start(e) | quick_xml::events::Event::Empty(e)) => {
                        for a in e.attributes() {
                            a.unwrap_or_else(|err| {
                                panic!("{} : {err}", fichier.name().unwrap_or_default())
                            });
                        }
                    }
                    Ok(_) => {}
                    Err(e) => panic!("{} mal formé : {e}", fichier.name().unwrap_or_default()),
                }
            }
        }
    }
}
