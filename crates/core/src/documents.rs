//! Lecture des documents qui ne sont pas des tableurs : Word (.docx), LibreOffice
//! Writer (.odt), PDF et texte brut.
//!
//! Les tableaux des documents deviennent des lignes de cellules ; les paragraphes
//! deviennent des lignes découpées sur les tabulations ou les grands espaces (les
//! colonnes d'un bon de livraison PDF). Le résultat passe ensuite par l'analyse
//! habituelle de l'assistant d'import, et peut être confié à l'IA si le document
//! est trop désordonné.

use std::io::{Cursor, Read};

use quick_xml::events::Event;
use quick_xml::Reader;

/// Nature d'un fichier envoyé à l'assistant d'import.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypeFichier {
    /// Excel, LibreOffice Calc (lu par calamine).
    Tableur,
    /// Word .docx
    Word,
    /// LibreOffice Writer .odt
    Writer,
    Pdf,
    /// Photo ou scan (JPEG, PNG, WebP) : seule une IA « vision » peut la lire.
    Image,
    /// Ancien format Word (.doc) : non pris en charge.
    WordAncien,
    /// CSV, TSV, TXT…
    Texte,
}

impl TypeFichier {
    /// Document « mis en page » (pas un tableau) : l'IA le lit mieux que l'analyse.
    pub fn est_document(self) -> bool {
        matches!(self, Self::Word | Self::Writer | Self::Pdf | Self::Image)
    }
}

fn entree_zip(octets: &[u8], nom: &str) -> Option<Vec<u8>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(octets)).ok()?;
    let mut f = archive.by_name(nom).ok()?;
    if f.size() > 100 * 1024 * 1024 {
        return None;
    }
    let mut v = Vec::new();
    f.read_to_end(&mut v).ok()?;
    Some(v)
}

/// Devine la nature d'un fichier d'après ses premiers octets (puis son nom).
pub fn type_fichier(octets: &[u8], nom_fichier: &str) -> TypeFichier {
    if octets.starts_with(b"PK\x03\x04") {
        if entree_zip(octets, "word/document.xml").is_some() {
            return TypeFichier::Word;
        }
        let mime = entree_zip(octets, "mimetype").unwrap_or_default();
        if mime.starts_with(b"application/vnd.oasis.opendocument.text") {
            return TypeFichier::Writer;
        }
        return TypeFichier::Tableur;
    }
    if octets.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        let nom = nom_fichier.to_lowercase();
        return if nom.ends_with(".doc") || nom.ends_with(".dot") {
            TypeFichier::WordAncien
        } else {
            TypeFichier::Tableur
        };
    }
    if octets.starts_with(b"%PDF") {
        return TypeFichier::Pdf;
    }
    if type_image(octets).is_some() {
        return TypeFichier::Image;
    }
    TypeFichier::Texte
}

/// Type MIME d'une image (JPEG, PNG, WebP), sinon `None`.
pub fn type_image(octets: &[u8]) -> Option<&'static str> {
    if octets.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if octets.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if octets.len() > 12 && &octets[0..4] == b"RIFF" && &octets[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// Découpe une ligne de texte en cellules : tabulations, « | », ou au moins deux espaces.
pub fn decouper_ligne(ligne: &str) -> Vec<String> {
    let ligne = ligne.replace('\u{a0}', " ");
    let morceaux: Vec<String> = if ligne.contains('\t') {
        ligne.split('\t').map(|c| c.trim().to_string()).collect()
    } else if ligne.matches('|').count() >= 2 {
        ligne
            .trim()
            .trim_matches('|')
            .split('|')
            .map(|c| c.trim().to_string())
            .collect()
    } else {
        let mut cellules = Vec::new();
        let mut courante = String::new();
        let mut espaces = 0;
        for c in ligne.trim().chars() {
            if c == ' ' {
                espaces += 1;
                continue;
            }
            if espaces >= 2 && !courante.is_empty() {
                cellules.push(std::mem::take(&mut courante));
            } else if espaces == 1 {
                courante.push(' ');
            }
            espaces = 0;
            courante.push(c);
        }
        if !courante.is_empty() {
            cellules.push(courante);
        }
        cellules
    };
    let mut l = morceaux;
    while l.last().is_some_and(|c| c.is_empty()) {
        l.pop();
    }
    l
}

/// Balises XML d'un traitement de texte.
struct Balises {
    paragraphes: &'static [&'static str],
    ligne: &'static str,
    cellule: &'static str,
    texte: &'static str,
    tabulation: &'static str,
    espace: &'static str,
    retour: &'static str,
}

const WORD: Balises = Balises {
    paragraphes: &["w:p"],
    ligne: "w:tr",
    cellule: "w:tc",
    texte: "w:t",
    tabulation: "w:tab",
    espace: "__aucun__",
    retour: "w:br",
};

const WRITER: Balises = Balises {
    paragraphes: &["text:p", "text:h"],
    ligne: "table:table-row",
    cellule: "table:table-cell",
    texte: "__tout__",
    tabulation: "text:tab",
    espace: "text:s",
    retour: "text:line-break",
};

/// Lit le XML d'un document texte : tableaux → lignes de cellules, paragraphes → lignes.
fn lire_xml(xml: &str, b: &Balises) -> Vec<Vec<String>> {
    let mut lecteur = Reader::from_str(xml);
    let mut lignes: Vec<Vec<String>> = Vec::new();
    let mut ligne_tableau: Vec<String> = Vec::new();
    let mut cellule = String::new();
    let mut paragraphe = String::new();
    let mut profondeur_tableau = 0usize;
    let mut dans_texte = false;
    loop {
        match lecteur.read_event() {
            Ok(Event::Start(e)) => {
                let nom = e.name();
                let n: &str = nom.as_ref();
                if n == b.ligne {
                    profondeur_tableau += 1;
                    if profondeur_tableau == 1 {
                        ligne_tableau.clear();
                    }
                } else if n == b.cellule && profondeur_tableau == 1 {
                    cellule.clear();
                } else if n == b.texte {
                    dans_texte = true;
                }
            }
            Ok(Event::Empty(e)) => {
                let nom = e.name();
                let n: &str = nom.as_ref();
                if n == b.tabulation {
                    paragraphe.push('\t');
                } else if n == b.espace || n == b.retour {
                    paragraphe.push(' ');
                } else if n == b.cellule && profondeur_tableau == 1 {
                    ligne_tableau.push(String::new());
                }
            }
            Ok(Event::Text(t)) => {
                if dans_texte || b.texte == "__tout__" {
                    paragraphe.push_str(&t.into_inner());
                }
            }
            Ok(Event::GeneralRef(r)) => {
                if dans_texte || b.texte == "__tout__" {
                    let nom = r.into_inner();
                    match nom.as_ref() {
                        "amp" => paragraphe.push('&'),
                        "lt" => paragraphe.push('<'),
                        "gt" => paragraphe.push('>'),
                        "quot" => paragraphe.push('"'),
                        "apos" => paragraphe.push('\''),
                        n => {
                            let code = n
                                .strip_prefix("#x")
                                .and_then(|h| u32::from_str_radix(h, 16).ok())
                                .or_else(|| n.strip_prefix('#').and_then(|d| d.parse().ok()));
                            if let Some(c) = code.and_then(char::from_u32) {
                                paragraphe.push(c);
                            }
                        }
                    }
                }
            }
            Ok(Event::End(e)) => {
                let nom = e.name();
                let n: &str = nom.as_ref();
                if n == b.texte {
                    dans_texte = false;
                } else if b.paragraphes.contains(&n) {
                    let p = std::mem::take(&mut paragraphe);
                    if profondeur_tableau > 0 {
                        let p = p.replace('\t', " ");
                        if !cellule.is_empty() && !p.trim().is_empty() {
                            cellule.push(' ');
                        }
                        cellule.push_str(p.trim());
                    } else if !p.trim().is_empty() {
                        lignes.push(decouper_ligne(&p));
                    }
                } else if n == b.cellule && profondeur_tableau == 1 {
                    ligne_tableau.push(std::mem::take(&mut cellule).trim().to_string());
                } else if n == b.ligne {
                    profondeur_tableau = profondeur_tableau.saturating_sub(1);
                    if profondeur_tableau == 0 {
                        let mut l = std::mem::take(&mut ligne_tableau);
                        while l.last().is_some_and(|c| c.is_empty()) {
                            l.pop();
                        }
                        if !l.is_empty() {
                            lignes.push(l);
                        }
                    }
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    lignes
}

/// Lignes d'un document Word (.docx).
pub fn lire_word(octets: &[u8]) -> Option<Vec<Vec<String>>> {
    let xml = entree_zip(octets, "word/document.xml")?;
    Some(lire_xml(&String::from_utf8_lossy(&xml), &WORD))
}

/// Lignes d'un document LibreOffice Writer (.odt).
pub fn lire_writer(octets: &[u8]) -> Option<Vec<Vec<String>>> {
    let xml = entree_zip(octets, "content.xml")?;
    Some(lire_xml(&String::from_utf8_lossy(&xml), &WRITER))
}

/// Texte d'un PDF (vide pour un PDF scanné, qui ne contient que des images).
pub fn texte_pdf(octets: &[u8]) -> Option<String> {
    // La bibliothèque peut paniquer sur un PDF malformé : on s'en protège.
    let octets = octets.to_vec();
    std::panic::catch_unwind(move || pdf_extract::extract_text_from_mem(&octets).ok())
        .ok()
        .flatten()
}

/// Lignes d'un texte libre (PDF, TXT sans séparateur régulier).
pub fn lignes_texte(texte: &str) -> Vec<Vec<String>> {
    texte
        .lines()
        .map(decouper_ligne)
        .filter(|l| !l.is_empty())
        .collect()
}

/// Texte lisible d'une feuille, pour l'IA : une ligne par ligne, cellules séparées par « | ».
pub fn texte_de_lignes(lignes: &[Vec<String>], max_caracteres: usize) -> String {
    let mut s = String::new();
    for l in lignes {
        let ligne = l.iter().map(|c| c.trim()).collect::<Vec<_>>().join(" | ");
        let ligne = ligne.trim_matches(|c| c == ' ' || c == '|');
        if ligne.is_empty() {
            continue;
        }
        if s.len() + ligne.len() + 1 > max_caracteres {
            break;
        }
        s.push_str(ligne);
        s.push('\n');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoupage_des_lignes() {
        assert_eq!(
            decouper_ligne("Vis 4x40   12  pièce"),
            ["Vis 4x40", "12", "pièce"]
        );
        assert_eq!(decouper_ligne("a\tb\t\t"), ["a", "b"]);
        assert_eq!(
            decouper_ligne("| Réf | Désignation |"),
            ["Réf", "Désignation"]
        );
        assert_eq!(
            decouper_ligne("Une phrase normale."),
            ["Une phrase normale."]
        );
    }

    #[test]
    fn lecture_xml_word() {
        let xml = r#"<w:document><w:body>
            <w:p><w:r><w:t>Bon de livraison</w:t></w:r></w:p>
            <w:tbl>
              <w:tr><w:tc><w:p><w:r><w:t>Ref</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Nom</w:t></w:r></w:p></w:tc></w:tr>
              <w:tr><w:tc><w:p><w:r><w:t>A1</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Vis &amp; écrou</w:t></w:r></w:p></w:tc></w:tr>
            </w:tbl>
            <w:p><w:r><w:t>Gants</w:t><w:tab/><w:t>10</w:t></w:r></w:p>
        </w:body></w:document>"#;
        let l = lire_xml(xml, &WORD);
        assert_eq!(
            l,
            vec![
                vec!["Bon de livraison".to_string()],
                vec!["Ref".into(), "Nom".into()],
                vec!["A1".into(), "Vis & écrou".into()],
                vec!["Gants".into(), "10".into()],
            ]
        );
    }

    #[test]
    fn detection_des_types() {
        assert_eq!(type_fichier(b"%PDF-1.7 ...", "a.pdf"), TypeFichier::Pdf);
        assert_eq!(
            type_fichier(&[0xFF, 0xD8, 0xFF, 0xE0], "photo.jpg"),
            TypeFichier::Image
        );
        assert_eq!(type_fichier(b"code;nom\n1;a", "a.csv"), TypeFichier::Texte);
        assert_eq!(
            type_fichier(&[0xD0, 0xCF, 0x11, 0xE0, 0], "vieux.doc"),
            TypeFichier::WordAncien
        );
    }
}
