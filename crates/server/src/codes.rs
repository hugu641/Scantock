//! Génération d'images SVG : QR codes et codes-barres Code128.

use qrcode::render::svg;
use qrcode::{EcLevel, QrCode};

/// Génère un QR code SVG pour un texte.
pub fn qr_svg(texte: &str, taille_min: u32) -> Result<String, String> {
    let code = QrCode::with_error_correction_level(texte.as_bytes(), EcLevel::M)
        .map_err(|_| "Texte trop long pour un QR code".to_string())?;
    Ok(code
        .render::<svg::Color>()
        .min_dimensions(taille_min, taille_min)
        .quiet_zone(true)
        .dark_color(svg::Color("#000000"))
        .light_color(svg::Color("#ffffff"))
        .build())
}

/// Échappe un texte pour l'insérer dans du XML / SVG.
pub fn echapper_xml(s: &str) -> String {
    let mut r = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => r.push_str("&amp;"),
            '<' => r.push_str("&lt;"),
            '>' => r.push_str("&gt;"),
            '"' => r.push_str("&quot;"),
            '\'' => r.push_str("&apos;"),
            c => r.push(c),
        }
    }
    r
}

/// Génère un code-barres Code128 (jeu B) en SVG, avec le texte lisible en dessous.
pub fn code128_svg(texte: &str, avec_texte: bool) -> Result<String, String> {
    if texte.is_empty() || texte.len() > 80 {
        return Err("Le code doit contenir 1 à 80 caractères".into());
    }
    if !texte.chars().all(|c| (' '..='~').contains(&c)) {
        return Err("Le Code128 n'accepte que les caractères ASCII imprimables".into());
    }
    // `Ɓ` sélectionne le jeu de caractères B (ASCII 32 à 127).
    let code = barcoders::sym::code128::Code128::new(format!("Ɓ{texte}"))
        .map_err(|e| format!("Code128 impossible : {e:?}"))?;
    let modules = code.encode();
    let marge = 10usize; // zone de silence (en modules)
    let largeur = modules.len() + 2 * marge;
    let hauteur_barres = 50usize;
    let hauteur = if avec_texte {
        hauteur_barres + 14
    } else {
        hauteur_barres
    };
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {largeur} {hauteur}\" \
         preserveAspectRatio=\"none\" shape-rendering=\"crispEdges\">\
         <rect width=\"100%\" height=\"100%\" fill=\"#fff\"/><path fill=\"#000\" d=\""
    );
    // Regroupe les modules noirs consécutifs en rectangles.
    let mut i = 0;
    while i < modules.len() {
        if modules[i] == 1 {
            let debut = i;
            while i < modules.len() && modules[i] == 1 {
                i += 1;
            }
            svg.push_str(&format!(
                "M{} 0h{}v{}h-{}z",
                debut + marge,
                i - debut,
                hauteur_barres,
                i - debut
            ));
        } else {
            i += 1;
        }
    }
    svg.push_str("\"/>");
    if avec_texte {
        svg.push_str(&format!(
            "<text x=\"{}\" y=\"{}\" font-family=\"monospace\" font-size=\"11\" \
             text-anchor=\"middle\" fill=\"#000\">{}</text>",
            largeur / 2,
            hauteur - 2,
            echapper_xml(texte)
        ));
    }
    svg.push_str("</svg>");
    Ok(svg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qr_et_code128() {
        let qr = qr_svg("STK-000001", 100).unwrap();
        assert!(qr.starts_with("<?xml") || qr.contains("<svg"));
        let bc = code128_svg("STK-000001", true).unwrap();
        assert!(bc.contains("<path"));
        assert!(bc.contains(">STK-000001</text>"));
        assert!(code128_svg("é", true).is_err());
        assert_eq!(echapper_xml("<a&\"b\">"), "&lt;a&amp;&quot;b&quot;&gt;");
    }
}
