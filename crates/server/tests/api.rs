//! Tests d'intégration de l'API REST (sans réseau : appels directs au routeur).

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

use scantock_core::Base;
use scantock_server::{routeur, Etat, InfoConnexion};

/// Routeur sur une base en mémoire.
async fn app() -> Router {
    let base = Base::en_memoire().await.expect("base");
    let dossier = std::env::temp_dir().join(format!(
        "scantock-api-{}-{}",
        std::process::id(),
        rand_suffixe()
    ));
    std::fs::create_dir_all(&dossier).expect("dossier");
    routeur(Etat::nouveau(base, dossier, InfoConnexion::default()))
}

fn rand_suffixe() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

/// Envoie une requête et renvoie (statut, corps JSON).
async fn appel(
    app: &Router,
    methode: &str,
    uri: &str,
    jeton: Option<&str>,
    corps: Option<Value>,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method(methode).uri(uri);
    if let Some(j) = jeton {
        req = req.header(header::AUTHORIZATION, format!("Bearer {j}"));
    }
    let req = match corps {
        Some(c) => req
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(c.to_string())),
        None => req.body(Body::empty()),
    }
    .expect("requête");
    let rep = app.clone().oneshot(req).await.expect("réponse");
    let statut = rep.status();
    let octets = rep.into_body().collect().await.expect("corps").to_bytes();
    let v = serde_json::from_slice(&octets).unwrap_or(Value::Null);
    (statut, v)
}

/// Installe Scantock et renvoie le jeton de l'administrateur.
async fn installer(app: &Router) -> String {
    let (s, v) = appel(
        app,
        "POST",
        "/api/v1/installation",
        None,
        Some(json!({"nom": "Admin", "pin": "1234"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    v["jeton"].as_str().expect("jeton").to_string()
}

#[tokio::test]
async fn installation_et_connexion() {
    let app = app().await;
    let (_, v) = appel(&app, "GET", "/api/v1/statut", None, None).await;
    assert_eq!(v["initialise"], false);
    let jeton = installer(&app).await;

    // Deuxième installation refusée.
    let (s, _) = appel(
        &app,
        "POST",
        "/api/v1/installation",
        None,
        Some(json!({"nom": "Pirate", "pin": "0000"})),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);

    let (_, v) = appel(&app, "GET", "/api/v1/statut", None, None).await;
    assert_eq!(v["initialise"], true);
    let id = v["utilisateurs"][0]["id"].as_i64().expect("id");

    let (s, v) = appel(
        &app,
        "POST",
        "/api/v1/connexion",
        None,
        Some(json!({"utilisateur_id": id, "pin": "9999"})),
    )
    .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert_eq!(v["erreur"], "Code PIN incorrect");

    let (s, v) = appel(
        &app,
        "POST",
        "/api/v1/connexion",
        None,
        Some(json!({"utilisateur_id": id, "pin": "1234"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(v["jeton"].is_string());

    let (s, v) = appel(&app, "GET", "/api/v1/moi", Some(&jeton), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["role"], "admin");

    // Déconnexion : le jeton n'est plus valable.
    let (s, _) = appel(&app, "POST", "/api/v1/deconnexion", Some(&jeton), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = appel(&app, "GET", "/api/v1/moi", Some(&jeton), None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn blocage_apres_trop_d_echecs() {
    let app = app().await;
    installer(&app).await;
    let (_, v) = appel(&app, "GET", "/api/v1/statut", None, None).await;
    let id = v["utilisateurs"][0]["id"].as_i64().expect("id");
    for _ in 0..5 {
        appel(
            &app,
            "POST",
            "/api/v1/connexion",
            None,
            Some(json!({"utilisateur_id": id, "pin": "0000"})),
        )
        .await;
    }
    // Même le bon PIN est refusé pendant le blocage.
    let (s, _) = appel(
        &app,
        "POST",
        "/api/v1/connexion",
        None,
        Some(json!({"utilisateur_id": id, "pin": "1234"})),
    )
    .await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn authentification_obligatoire() {
    let app = app().await;
    let (s, v) = appel(&app, "GET", "/api/v1/produits", None, None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert!(v["erreur"].as_str().is_some());
    let (s, _) = appel(&app, "GET", "/api/v1/produits", Some("faux"), None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn cycle_produit_et_mouvements() {
    let app = app().await;
    let j = installer(&app).await;
    let j = Some(j.as_str());

    let (s, p) = appel(
        &app,
        "POST",
        "/api/v1/produits",
        j,
        Some(json!({"code": "EAN123", "nom": "Gants", "quantite": 10, "seuil_min": 3})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{p}");
    let id = p["id"].as_i64().expect("id");

    // Recherche par code.
    let (s, v) = appel(&app, "GET", "/api/v1/produits/code/EAN123", j, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["nom"], "Gants");
    let (s, v) = appel(&app, "GET", "/api/v1/produits/code/INCONNU", j, None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(v["code"], "code_inconnu");

    // Code en double.
    let (s, _) = appel(
        &app,
        "POST",
        "/api/v1/produits",
        j,
        Some(json!({"code": "EAN123", "nom": "Doublon"})),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);

    // Sortie, entrée, inventaire.
    let url = format!("/api/v1/produits/{id}/mouvements");
    let (s, v) = appel(
        &app,
        "POST",
        &url,
        j,
        Some(json!({"type": "sortie", "quantite": 8})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(v["produit"]["quantite"], 2.0);
    assert_eq!(v["produit"]["stock_bas"], true);

    let (s, v) = appel(
        &app,
        "POST",
        &url,
        j,
        Some(json!({"type": "sortie", "quantite": 3})),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(v["code"], "stock_insuffisant");

    let (s, _) = appel(
        &app,
        "POST",
        &url,
        j,
        Some(json!({"type": "entree", "quantite": -1})),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let (s, _) = appel(
        &app,
        "POST",
        &url,
        j,
        Some(json!({"type": "volatilise", "quantite": 1})),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let (s, v) = appel(
        &app,
        "POST",
        &url,
        j,
        Some(json!({"type": "inventaire", "quantite": 42, "note": "Comptage annuel"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(v["produit"]["quantite"], 42.0);

    // Historique.
    let (s, v) = appel(&app, "GET", "/api/v1/mouvements?type=inventaire", j, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["total"], 1);
    assert_eq!(v["mouvements"][0]["utilisateur_nom"], "Admin");
    let (_, v) = appel(&app, "GET", "/api/v1/mouvements", j, None).await;
    assert_eq!(v["total"], 3); // stock initial + sortie + inventaire

    // Tableau de bord.
    let (s, v) = appel(&app, "GET", "/api/v1/tableau-de-bord", j, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["nb_produits"], 1);

    // Modification puis suppression.
    let (s, v) = appel(
        &app,
        "PUT",
        &format!("/api/v1/produits/{id}"),
        j,
        Some(
            json!({"code": "EAN123", "nom": "Gants nitrile", "codes_secondaires": ["STK-000777"]}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["codes"].as_array().map(Vec::len), Some(2));
    let (s, _) = appel(&app, "DELETE", &format!("/api/v1/produits/{id}"), j, None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = appel(&app, "GET", &format!("/api/v1/produits/{id}"), j, None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // L'historique est conservé.
    let (_, v) = appel(&app, "GET", "/api/v1/mouvements", j, None).await;
    assert_eq!(v["total"], 3);
}

#[tokio::test]
async fn roles_et_droits() {
    let app = app().await;
    let admin = installer(&app).await;
    let (s, u) = appel(
        &app,
        "POST",
        "/api/v1/utilisateurs",
        Some(&admin),
        Some(json!({"nom": "Lecteur", "pin": "5555", "role": "lecture"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let (_, v) = appel(
        &app,
        "POST",
        "/api/v1/connexion",
        None,
        Some(json!({"utilisateur_id": u["id"], "pin": "5555"})),
    )
    .await;
    let lecteur = v["jeton"].as_str().expect("jeton").to_string();

    // Lecture autorisée, écriture interdite.
    let (s, _) = appel(&app, "GET", "/api/v1/produits", Some(&lecteur), None).await;
    assert_eq!(s, StatusCode::OK);
    let (s, v) = appel(
        &app,
        "POST",
        "/api/v1/produits",
        Some(&lecteur),
        Some(json!({"nom": "Interdit"})),
    )
    .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert_eq!(v["code"], "interdit");
    let (s, _) = appel(&app, "GET", "/api/v1/utilisateurs", Some(&lecteur), None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = appel(&app, "GET", "/api/v1/backup", Some(&lecteur), None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn referentiels_reglages_et_codes() {
    let app = app().await;
    let j = installer(&app).await;
    let j = Some(j.as_str());
    let (s, c) = appel(
        &app,
        "POST",
        "/api/v1/categories",
        j,
        Some(json!({"nom": "Électricité", "couleur": "#FFAA00"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(c["couleur"], "#ffaa00");
    let (s, _) = appel(
        &app,
        "POST",
        "/api/v1/categories",
        j,
        Some(json!({"nom": "  ÉLECTRICITé "})),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, _) = appel(
        &app,
        "POST",
        "/api/v1/emplacements",
        j,
        Some(json!({"nom": "Bac 3", "description": "Sous l'établi"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);

    let (s, v) = appel(
        &app,
        "PUT",
        "/api/v1/reglages",
        j,
        Some(json!({"nom_entreprise": "Atelier Dupont"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["nom_entreprise"], "Atelier Dupont");
    let (s, _) = appel(
        &app,
        "PUT",
        "/api/v1/reglages",
        j,
        Some(json!({"pirate": "1"})),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let (s, v) = appel(&app, "POST", "/api/v1/codes/interne", j, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["code"], "STK-000001");

    // QR et Code128 publics (images SVG).
    let rep = app
        .clone()
        .oneshot(
            Request::get("/api/v1/qr/STK-000001.svg")
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("rep");
    assert_eq!(rep.status(), StatusCode::OK);
    assert_eq!(
        rep.headers()
            .get(header::CONTENT_TYPE)
            .map(|v| v.as_bytes()),
        Some(&b"image/svg+xml"[..])
    );
    let (s, _) = appel(&app, "GET", "/api/v1/code128/%C3%A9t%C3%A9.svg", None, None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn export_import_csv() {
    let app = app().await;
    let j = installer(&app).await;
    let csv = "\u{feff}code;nom;categorie;quantite;prix_achat\nA1;Vis;Visserie;12,5;0,10\nB2;Écrou;Visserie;3;\n";
    let rep = app
        .clone()
        .oneshot(
            Request::post("/api/v1/import.csv")
                .header(header::AUTHORIZATION, format!("Bearer {j}"))
                .header(header::CONTENT_TYPE, "text/csv")
                .body(Body::from(csv))
                .expect("req"),
        )
        .await
        .expect("rep");
    assert_eq!(rep.status(), StatusCode::OK);
    let v: Value =
        serde_json::from_slice(&rep.into_body().collect().await.expect("corps").to_bytes())
            .expect("json");
    assert_eq!(v["crees"], 2, "{v}");

    // Export via le paramètre ?jeton= (lien de téléchargement).
    let rep = app
        .clone()
        .oneshot(
            Request::get(format!("/api/v1/export.csv?jeton={j}"))
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("rep");
    assert_eq!(rep.status(), StatusCode::OK);
    let texte = String::from_utf8(
        rep.into_body()
            .collect()
            .await
            .expect("corps")
            .to_bytes()
            .to_vec(),
    )
    .expect("utf8");
    assert!(texte.starts_with('\u{feff}'));
    assert!(texte.contains("A1;Vis;;Visserie;;pièce;12,5;0;0,1;;"));

    // Classeur Excel complet (plusieurs onglets).
    let rep = app
        .clone()
        .oneshot(
            Request::get(format!("/api/v1/export.xlsx?jeton={j}"))
                .body(Body::empty())
                .expect("req"),
        )
        .await
        .expect("rep");
    assert_eq!(rep.status(), StatusCode::OK);
    let nom = rep.headers()[header::CONTENT_DISPOSITION]
        .to_str()
        .expect("en-tête")
        .to_string();
    assert!(
        nom.contains("scantock-stock-") && nom.contains(".xlsx"),
        "{nom}"
    );
    let octets = rep.into_body().collect().await.expect("corps").to_bytes();
    let mut classeur = zip::ZipArchive::new(std::io::Cursor::new(octets.to_vec())).expect("zip");
    let mut lire = |n: &str| {
        let mut f = classeur.by_name(n).expect(n);
        let mut t = String::new();
        std::io::Read::read_to_string(&mut f, &mut t).expect("lecture");
        t
    };
    let feuilles = lire("xl/workbook.xml");
    for onglet in [
        "Résumé",
        "Articles",
        "À commander",
        "Par catégorie",
        "Mouvements",
    ] {
        assert!(feuilles.contains(onglet), "{onglet} : {feuilles}");
    }
    let articles = lire("xl/worksheets/sheet2.xml");
    assert!(
        articles.contains(">Vis<") && articles.contains("<v>12.5</v>"),
        "{articles}"
    );
    // L'écrou à 3 sans seuil n'est pas à commander, la feuille existe quand même.
    assert!(lire("xl/worksheets/sheet3.xml").contains("Manque"));
    // Le fichier s'ouvre comme un vrai classeur (lecteur indépendant).
    use calamine::Reader;
    let mut x: calamine::Xlsx<_> =
        calamine::Xlsx::new(std::io::Cursor::new(octets.to_vec())).expect("xlsx lisible");
    let feuille = x.worksheet_range("Articles").expect("onglet Articles");
    assert_eq!(
        feuille.get_value((0, 1)),
        Some(&calamine::Data::String("Nom".into()))
    );
    assert_eq!(
        feuille.get_value((1, 4)),
        Some(&calamine::Data::Float(12.5))
    );

    // Sauvegardes automatiques : dossier indiqué, noms contrôlés.
    let (s, v) = appel(&app, "GET", "/api/v1/sauvegardes", Some(&j), None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(
        v["dossier"]
            .as_str()
            .expect("dossier")
            .ends_with("sauvegardes"),
        "{v}"
    );
    assert!(v["sauvegardes"].is_array());
    let (s, _) = appel(
        &app,
        "GET",
        "/api/v1/sauvegardes/..%2Fscantock.db",
        Some(&j),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = appel(
        &app,
        "GET",
        "/api/v1/sauvegardes/sauvegarde-2020-01-01.db",
        Some(&j),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn interface_web_et_route_inconnue() {
    let app = app().await;
    let rep = app
        .clone()
        .oneshot(Request::get("/stock").body(Body::empty()).expect("req"))
        .await
        .expect("rep");
    assert_eq!(rep.status(), StatusCode::OK);
    assert!(rep.headers().contains_key(header::CONTENT_SECURITY_POLICY));
    let (s, v) = appel(&app, "GET", "/api/v1/nimporte", None, None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(v["erreur"], "Route d'API inconnue");
}

#[tokio::test]
async fn scan_distant_telephone_vers_pc() {
    let app = app().await;
    let j = installer(&app).await;
    // Sans session, impossible de créer un appairage.
    let (s, _) = appel(&app, "POST", "/api/v1/scan-distant", None, None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    let (s, v) = appel(&app, "POST", "/api/v1/scan-distant", Some(&j), None).await;
    assert_eq!(s, StatusCode::OK);
    let jeton = v["jeton"].as_str().expect("jeton").to_string();
    assert!(v["session"].is_string());

    // Le téléphone (non connecté) ouvre le lien puis envoie des codes.
    let url = format!("/api/v1/scan-distant/{jeton}");
    let (s, v) = appel(&app, "GET", &url, None, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["utilisateur"], "Admin");
    let (s, v) = appel(
        &app,
        "POST",
        &format!("{url}/code"),
        None,
        Some(json!({"code": " 3017620422003 "})),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["code"], "3017620422003");
    assert!(v["produit"].is_null());
    let (s, _) = appel(
        &app,
        "POST",
        &format!("{url}/code"),
        None,
        Some(json!({"code": ""})),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // Jeton inventé : refusé.
    let (s, v) = appel(&app, "GET", "/api/v1/scan-distant/inconnu", None, None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(v["code"], "appairage_expire");

    // Fin de l'appairage par le PC.
    let (s, _) = appel(&app, "DELETE", &url, Some(&j), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = appel(
        &app,
        "POST",
        &format!("{url}/code"),
        None,
        Some(json!({"code": "X"})),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn alerte_ntfy_quand_le_stock_passe_sous_le_seuil() {
    use std::sync::{Arc, Mutex};
    // Faux serveur ntfy : mémorise les notifications reçues.
    let recues: Arc<Mutex<Vec<Value>>> = Arc::default();
    let r2 = recues.clone();
    let faux_ntfy = Router::new().route(
        "/",
        axum::routing::post(move |axum::Json(v): axum::Json<Value>| {
            let r = r2.clone();
            async move {
                r.lock().expect("verrou").push(v);
                "ok"
            }
        }),
    );
    let ecoute = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("port");
    let port = ecoute.local_addr().expect("adresse").port();
    tokio::spawn(async move {
        let _ = axum::serve(ecoute, faux_ntfy).await;
    });

    let app = app().await;
    let j = installer(&app).await;
    let j = Some(j.as_str());
    let (s, v) = appel(
        &app,
        "PUT",
        "/api/v1/reglages",
        j,
        Some(json!({"alerte_ntfy": format!("http://127.0.0.1:{port}/atelier"), "smtp_mot_de_passe": "secret"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    // Le mot de passe n'est jamais renvoyé en clair.
    assert_eq!(v["smtp_mot_de_passe"], scantock_server::alertes::MASQUE);

    let (_, p) = appel(
        &app,
        "POST",
        "/api/v1/produits",
        j,
        Some(json!({"code": "GANTS", "nom": "Gants", "quantite": 6, "seuil_min": 3})),
    )
    .await;
    let url = format!("/api/v1/produits/{}/mouvements", p["id"]);
    // 6 → 4 : au-dessus du seuil, pas d'alerte. 4 → 3 : alerte. 3 → 2 : déjà sous le seuil.
    for q in [2, 1, 1] {
        let (s, _) = appel(
            &app,
            "POST",
            &url,
            j,
            Some(json!({"type": "sortie", "quantite": q})),
        )
        .await;
        assert_eq!(s, StatusCode::CREATED);
    }
    for _ in 0..50 {
        if !recues.lock().expect("verrou").is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let recues = recues.lock().expect("verrou").clone();
    assert_eq!(recues.len(), 1, "{recues:?}");
    assert_eq!(recues[0]["topic"], "atelier");
    assert_eq!(recues[0]["title"], "Stock bas · Gants");
    assert!(recues[0]["message"]
        .as_str()
        .unwrap_or("")
        .contains("Plus que 3 pièce"));
}

#[tokio::test]
async fn creation_depuis_le_telephone_ou_le_pc_jamais_les_deux() {
    let app = app().await;
    let j = installer(&app).await;
    let (_, v) = appel(&app, "POST", "/api/v1/scan-distant", Some(&j), None).await;
    let url = format!(
        "/api/v1/scan-distant/{}",
        v["jeton"].as_str().expect("jeton")
    );
    let reserver = |code: &str, ou: &str| json!({"code": code, "ou": ou});

    // Le téléphone réserve la création : le PC est refusé.
    let (s, _) = appel(
        &app,
        "POST",
        &format!("{url}/creation"),
        None,
        Some(reserver("NEUF-1", "telephone")),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, v) = appel(
        &app,
        "POST",
        &format!("{url}/creation"),
        None,
        Some(reserver("NEUF-1", "pc")),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(v["erreur"], "Création déjà en cours sur le téléphone");
    let (_, v) = appel(
        &app,
        "GET",
        &format!("{url}/produit?code=NEUF-1"),
        None,
        None,
    )
    .await;
    assert_eq!(v["creation"], "telephone");

    // Le téléphone crée l'article (sans être connecté) : la réservation est libérée.
    let (_, r) = appel(&app, "GET", &format!("{url}/referentiels"), None, None).await;
    assert!(r["categories"].is_array());
    let (s, p) = appel(
        &app,
        "POST",
        &format!("{url}/produits"),
        None,
        Some(json!({"code": "NEUF-1", "nom": "Article neuf", "quantite": 2})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{p}");
    let (_, v) = appel(
        &app,
        "GET",
        &format!("{url}/produit?code=NEUF-1"),
        None,
        None,
    )
    .await;
    assert_eq!(v["produit"]["nom"], "Article neuf");
    assert!(v["creation"].is_null());
    // L'historique attribue la création à l'utilisateur du PC.
    let (_, m) = appel(&app, "GET", "/api/v1/mouvements", Some(&j), None).await;
    assert_eq!(m["mouvements"][0]["utilisateur_nom"], "Admin");

    // Le PC réserve un autre code : le téléphone ne peut pas le créer.
    let (s, _) = appel(
        &app,
        "POST",
        &format!("{url}/creation"),
        None,
        Some(reserver("NEUF-2", "pc")),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = appel(
        &app,
        "POST",
        &format!("{url}/produits"),
        None,
        Some(json!({"code": "NEUF-2", "nom": "Doublon"})),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    // Le PC abandonne : le téléphone peut alors le créer.
    let (s, _) = appel(
        &app,
        "DELETE",
        &format!("{url}/creation?code=NEUF-2"),
        None,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = appel(
        &app,
        "POST",
        &format!("{url}/creation"),
        None,
        Some(reserver("NEUF-2", "telephone")),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn ajout_et_retrait_depuis_le_telephone() {
    let app = app().await;
    let j = installer(&app).await;
    let (_, p) = appel(
        &app,
        "POST",
        "/api/v1/produits",
        Some(&j),
        Some(json!({"code": "VIS-1", "nom": "Vis", "quantite": 10})),
    )
    .await;
    let (_, v) = appel(&app, "POST", "/api/v1/scan-distant", Some(&j), None).await;
    let url = format!(
        "/api/v1/scan-distant/{}",
        v["jeton"].as_str().expect("jeton")
    );

    // Le téléphone scanne en décidant lui-même de l'action.
    let (s, v) = appel(
        &app,
        "POST",
        &format!("{url}/code"),
        None,
        Some(json!({"code": "VIS-1", "appliquer": false})),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["produit"]["quantite"], 10.0);

    let mvt = format!("{url}/produits/{}/mouvements", p["id"]);
    let (s, v) = appel(
        &app,
        "POST",
        &mvt,
        None,
        Some(json!({"type": "sortie", "quantite": 3})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["produit"]["quantite"], 7.0);
    let (_, v) = appel(
        &app,
        "POST",
        &mvt,
        None,
        Some(json!({"type": "entree", "quantite": 5})),
    )
    .await;
    assert_eq!(v["produit"]["quantite"], 12.0);
    // Stock insuffisant : refusé avec un message clair.
    let (s, v) = appel(
        &app,
        "POST",
        &mvt,
        None,
        Some(json!({"type": "sortie", "quantite": 50})),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(v["code"], "stock_insuffisant");
    // L'historique attribue les mouvements à l'utilisateur du PC.
    let (_, m) = appel(
        &app,
        "GET",
        "/api/v1/mouvements?type=sortie",
        Some(&j),
        None,
    )
    .await;
    assert_eq!(m["mouvements"][0]["utilisateur_nom"], "Admin");
    // Lien inventé : refusé.
    let (s, _) = appel(
        &app,
        "POST",
        &format!("/api/v1/scan-distant/faux/produits/{}/mouvements", p["id"]),
        None,
        Some(json!({"type": "sortie", "quantite": 1})),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn verification_et_demande_de_mise_a_jour() {
    // GitHub injoignable dans les tests : l'erreur est renvoyée, pas un échec.
    std::env::set_var("SCANTOCK_GITHUB_API", "http://127.0.0.1:9");
    let app = app().await;
    let j = installer(&app).await;
    let (_, u) = appel(
        &app,
        "POST",
        "/api/v1/utilisateurs",
        Some(&j),
        Some(json!({"nom": "Lucas", "pin": "1111", "role": "utilisateur"})),
    )
    .await;
    let (_, v) = appel(
        &app,
        "POST",
        "/api/v1/connexion",
        None,
        Some(json!({"utilisateur_id": u["id"], "pin": "1111"})),
    )
    .await;
    let lucas = v["jeton"].as_str().expect("jeton").to_string();
    // Réservé aux administrateurs.
    let (s, _) = appel(&app, "GET", "/api/v1/mise-a-jour", Some(&lucas), None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = appel(&app, "POST", "/api/v1/mise-a-jour", Some(&lucas), None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    let (s, v) = appel(&app, "GET", "/api/v1/mise-a-jour", Some(&j), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
    assert!(v["erreur"].is_string());
    assert!(v["demande_en_attente"].is_null());
    let (s, _) = appel(&app, "POST", "/api/v1/mise-a-jour", Some(&j), None).await;
    assert_eq!(s, StatusCode::OK);
    let (_, v) = appel(&app, "GET", "/api/v1/mise-a-jour", Some(&j), None).await;
    assert!(v["demande_en_attente"].is_string());
}

#[tokio::test]
async fn assistant_import_excel() {
    let app = app().await;
    let j = installer(&app).await;
    // Classeur Excel réaliste : titre au-dessus, ligne TOTAL, colonne Fournisseur.
    let mut classeur = rust_xlsxwriter::Workbook::new();
    let f = classeur.add_worksheet();
    let lignes: [&[&str]; 5] = [
        &["Inventaire atelier"],
        &["Réf.", "Désignation", "Qté", "Fournisseur", "Remarque"],
        &["3017620422003", "Vis inox", "12", "Würth", "fragile"],
        &["4006209012352", "Chevilles 8 mm", "3", "Fischer", ""],
        &["TOTAL", "", "15", "", ""],
    ];
    for (r, l) in lignes.iter().enumerate() {
        for (c, v) in l.iter().enumerate() {
            match v.parse::<f64>() {
                Ok(n) => f.write_number(r as u32, c as u16, n).map(|_| ()),
                Err(_) => f.write_string(r as u32, c as u16, *v).map(|_| ()),
            }
            .expect("écriture");
        }
    }
    let octets = classeur.save_to_buffer().expect("xlsx");
    let req = Request::post("/api/v1/import/fichier?nom=inventaire.xlsx")
        .header(header::AUTHORIZATION, format!("Bearer {j}"))
        .body(Body::from(octets))
        .expect("requête");
    let rep = app.clone().oneshot(req).await.expect("réponse");
    assert_eq!(rep.status(), StatusCode::OK);
    let v: Value =
        serde_json::from_slice(&rep.into_body().collect().await.expect("corps").to_bytes())
            .expect("json");
    assert_eq!(v["analyse"]["ligne_titres"], 1, "{v}");
    let roles: Vec<String> = v["analyse"]["colonnes"]
        .as_array()
        .expect("colonnes")
        .iter()
        .map(|c| c["role"].as_str().unwrap_or("").to_string())
        .collect();
    assert_eq!(roles, ["code", "nom", "quantite", "champ", "description"]);
    assert_eq!(v["nb_nouveaux"], 2);
    assert_eq!(v["apercu"][0]["nom"], "Vis inox");
    let jeton = v["jeton"].as_str().expect("jeton").to_string();

    // L'utilisateur ignore la colonne « Remarque » : nouvel aperçu.
    let choix = json!({"jeton": jeton, "feuille": 0, "ligne_titres": 1,
        "roles": ["code", "nom", "quantite", "champ", "ignorer"]});
    let (s, v) = appel(
        &app,
        "POST",
        "/api/v1/import/analyser",
        Some(&j),
        Some(choix.clone()),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        v["analyse"]["colonnes"][4]["explication"],
        "choisi par vous"
    );

    // Import (stock réel), puis le même fichier en réception (quantités ajoutées).
    let mut avec_mode = choix.clone();
    avec_mode["mode"] = json!("remplacer");
    let (s, r) = appel(
        &app,
        "POST",
        "/api/v1/import/appliquer",
        Some(&j),
        Some(avec_mode),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["crees"], 2);
    let (_, p) = appel(
        &app,
        "GET",
        "/api/v1/produits/code/3017620422003",
        Some(&j),
        None,
    )
    .await;
    assert_eq!(p["quantite"], 12.0);
    assert_eq!(p["champs"][0]["cle"], "Fournisseur");
    assert_eq!(
        p["champs"].as_array().map(Vec::len),
        Some(1),
        "Remarque ignorée"
    );
    // Le fichier n'est plus en mémoire après l'import.
    let (s, _) = appel(
        &app,
        "POST",
        "/api/v1/import/analyser",
        Some(&j),
        Some(choix),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn poste_de_scan_permanent() {
    let base = Base::en_memoire().await.expect("base");
    let dossier = std::env::temp_dir().join(format!(
        "scantock-poste-{}-{}",
        std::process::id(),
        rand_suffixe()
    ));
    std::fs::create_dir_all(&dossier).expect("dossier");
    let app = routeur(Etat::nouveau(
        base.clone(),
        dossier.clone(),
        InfoConnexion::default(),
    ));
    let j = installer(&app).await;

    // Réservé aux administrateurs ; un nom est obligatoire.
    let (s, _) = appel(&app, "GET", "/api/v1/postes-scan", None, None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _) = appel(
        &app,
        "POST",
        "/api/v1/postes-scan",
        Some(&j),
        Some(json!({"nom": "  "})),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let (s, v) = appel(
        &app,
        "POST",
        "/api/v1/postes-scan",
        Some(&j),
        Some(json!({"nom": "Atelier plaques"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let id = v["id"].as_i64().expect("id");
    let jeton = v["jeton"].as_str().expect("jeton").to_string();
    let url = format!("/api/v1/scan-distant/{jeton}");

    // Le téléphone ouvre le lien permanent et retire du stock, sans PC ni connexion.
    let (s, v) = appel(&app, "GET", &url, None, None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["poste"], "Atelier plaques");
    assert_eq!(v["peut_creer"], true);
    let (_, p) = appel(
        &app,
        "POST",
        "/api/v1/produits",
        Some(&j),
        Some(json!({"code": "PLAQUE-10", "nom": "Plaque 10 mm", "quantite": 20})),
    )
    .await;
    let pid = p["id"].as_i64().expect("id produit");
    let (s, v) = appel(
        &app,
        "POST",
        &format!("{url}/produits/{pid}/mouvements"),
        None,
        Some(json!({"type": "sortie", "quantite": 3})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["produit"]["quantite"], 17.0);

    // Le PC ne peut pas « arrêter » un poste permanent par l'appel d'appairage.
    let (s, _) = appel(&app, "DELETE", &url, Some(&j), None).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = appel(&app, "GET", &url, None, None).await;
    assert_eq!(s, StatusCode::OK);

    // Le lien survit au redémarrage du serveur.
    let etat = Etat::nouveau(base.clone(), dossier.clone(), InfoConnexion::default());
    etat.recharger_postes().await.expect("postes");
    let app2 = routeur(etat);
    let (s, _) = appel(&app2, "GET", &url, None, None).await;
    assert_eq!(s, StatusCode::OK);

    // Nouveau lien : l'ancien QR ne fonctionne plus.
    let (s, v) = appel(
        &app2,
        "POST",
        &format!("/api/v1/postes-scan/{id}/renouveler"),
        Some(&j),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = appel(&app2, "GET", &url, None, None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let nouveau = format!(
        "/api/v1/scan-distant/{}",
        v["jeton"].as_str().expect("jeton")
    );
    let (s, _) = appel(&app2, "GET", &nouveau, None, None).await;
    assert_eq!(s, StatusCode::OK);

    // Suppression : le QR est désactivé.
    let (s, _) = appel(
        &app2,
        "DELETE",
        &format!("/api/v1/postes-scan/{id}"),
        Some(&j),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = appel(&app2, "GET", &nouveau, None, None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, v) = appel(&app2, "GET", "/api/v1/postes-scan", Some(&j), None).await;
    assert_eq!(v, json!([]));
}

#[tokio::test]
async fn tutoriel_nouveaux_comptes() {
    let app = app().await;
    let j = installer(&app).await;
    // Le premier compte (nouveau) doit voir le tutoriel.
    let (s, v) = appel(&app, "GET", "/api/v1/moi/tutoriel", Some(&j), None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["vu"], false);
    let (s, _) = appel(
        &app,
        "PUT",
        "/api/v1/moi/tutoriel",
        Some(&j),
        Some(json!({"vu": true})),
    )
    .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (_, v) = appel(&app, "GET", "/api/v1/moi/tutoriel", Some(&j), None).await;
    assert_eq!(v["vu"], true);
    // Sans session : refusé.
    let (s, _) = appel(&app, "GET", "/api/v1/moi/tutoriel", None, None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn qr_par_categorie_liste_les_articles() {
    let app = app().await;
    let j = installer(&app).await;

    let (_, cat) = appel(
        &app,
        "POST",
        "/api/v1/categories",
        Some(&j),
        Some(json!({"nom": "Jaune", "couleur": "#f4c20d"})),
    )
    .await;
    let cid = cat["id"].as_i64().expect("id catégorie");
    for n in ["Plaque 50", "Plaque 100"] {
        appel(
            &app,
            "POST",
            "/api/v1/produits",
            Some(&j),
            Some(json!({"nom": n, "categorie_id": cid, "quantite": 10})),
        )
        .await;
    }
    // Un article d'une autre catégorie ne doit pas apparaître.
    appel(
        &app,
        "POST",
        "/api/v1/produits",
        Some(&j),
        Some(json!({"nom": "Tube bleu", "quantite": 5})),
    )
    .await;

    let (_, poste) = appel(
        &app,
        "POST",
        "/api/v1/postes-scan",
        Some(&j),
        Some(json!({"nom": "Atelier"})),
    )
    .await;
    let jeton = poste["jeton"].as_str().expect("jeton").to_string();

    // Sans connexion (le jeton du poste suffit) : la liste de la catégorie.
    let (s, v) = appel(
        &app,
        "GET",
        &format!("/api/v1/scan-distant/{jeton}/categorie/{cid}/produits"),
        None,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["categorie"]["nom"], "Jaune");
    assert_eq!(v["produits"].as_array().unwrap().len(), 2);

    // Catégorie inexistante : 404.
    let (s, _) = appel(
        &app,
        "GET",
        &format!("/api/v1/scan-distant/{jeton}/categorie/9999/produits"),
        None,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Jeton invalide : refusé.
    let (s, _) = appel(
        &app,
        "GET",
        &format!("/api/v1/scan-distant/jeton_bidon/categorie/{cid}/produits"),
        None,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // La liste des catégories est aussi accessible via le jeton du poste.
    let (s, v) = appel(
        &app,
        "GET",
        &format!("/api/v1/scan-distant/{jeton}/categories"),
        None,
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert!(v.as_array().unwrap().iter().any(|c| c["nom"] == "Jaune"));
}

/// Faux service d'IA compatible OpenAI : répond selon la tâche demandée.
async fn fausse_ia() -> u16 {
    let ia = Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(|axum::Json(v): axum::Json<Value>| async move {
            if v["model"] == "retire" {
                return (
                    StatusCode::NOT_FOUND,
                    axum::Json(json!({"error": {"message": "The model `retire` does not exist or you do not have access to it."}})),
                );
            }
            let consignes = v["messages"][0]["content"].as_str().unwrap_or("").to_string();
            let contenu = if consignes.contains("Tu compares des lignes") {
                // Choisit le premier article proposé ; vérifie que les consignes maison suivent.
                assert!(consignes.contains("1,5 mm = 1,6 mm"), "{consignes}");
                let q: Value = serde_json::from_str(v["messages"][1]["content"].as_str().unwrap_or("{}")).unwrap_or(Value::Null);
                let choix: Vec<Value> = q["lignes"].as_array().into_iter().flatten()
                    .map(|l| json!({"ligne": l["ligne"], "id": l["articles"][0]["id"]}))
                    .collect();
                json!({"choix": choix})
            } else if consignes.contains("bons de livraison (ou factures") {
                json!({"fournisseur": "Gammatec", "numero": "GT/OUT/02430", "date": "17/12/2026", "lignes": [
                    {"reference": "[F20-740]", "code_barres": "", "nom": "Formalu Evolution naturel mat 2 mm 1000 × 500", "description": "Sans adhésif", "quantite": 1, "unite": "plaque", "categorie": "Plaques", "prix": null, "frais": false},
                    {"reference": "F25-740", "code_barres": "", "nom": "Formalu Evolution naturel mat 2,5 mm 1000 × 500", "description": "Sans adhésif", "quantite": 2, "unite": "plaque", "categorie": "Plaques", "prix": null, "frais": false},
                    {"reference": "FL-001", "code_barres": "", "nom": "Frais de livraison FedEx", "description": "", "quantite": 1, "unite": "", "categorie": "", "prix": null, "frais": true}
                ]})
            } else if consignes.contains("Extrais CHAQUE article") {
                json!({"articles": [
                    {"code": "", "nom": "Gaine ICTA 20 mm", "quantite": 3, "unite": "pièce", "categorie": "electricite", "emplacement": "", "prix": null},
                    {"code": "4012345678901", "nom": "Cheville 8 mm", "quantite": 100, "unite": "pièce", "categorie": "", "emplacement": "", "prix": 0.05}
                ]})
            } else if consignes.contains("par catégorie") {
                json!({"categories": {"Cheville 8 mm": "Visserie"}})
            } else {
                json!({"nom": "Disjoncteur Legrand DX3 16 A", "description": "Disjoncteur 1P+N 16 A courbe C",
                       "marque": "Legrand", "reference_fabricant": "406773", "categorie": "ÉLECTRICITÉ",
                       "unite": "pièce", "champs": [{"cle": "Intensité", "valeur": "16 A"}], "confiance": 90})
            };
            (
                StatusCode::OK,
                axum::Json(json!({"choices": [{"message": {"content":
                    format!("Voici le résultat :\n```json\n{contenu}\n```")}}]})),
            )
        }),
    )
    .route(
        "/v1/models",
        axum::routing::get(|| async {
            axum::Json(json!({"data": [{"id": "nouveau-modele"}, {"id": "whisper-large-v3"}, {"id": "test"}]}))
        }),
    );
    let ecoute = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("port");
    let port = ecoute.local_addr().expect("adresse").port();
    tokio::spawn(async move {
        let _ = axum::serve(ecoute, ia).await;
    });
    port
}

#[tokio::test]
async fn l_ia_lit_les_documents_range_et_remplit_les_fiches() {
    let port = fausse_ia().await;
    let app = app().await;
    let j = installer(&app).await;
    let js = Some(j.as_str());
    let (s, v) = appel(
        &app,
        "PUT",
        "/api/v1/reglages",
        js,
        Some(json!({"ia_url": format!("http://127.0.0.1:{port}/v1"), "ia_modele": "test", "ia_cle": "secret", "web_fournisseur": "aucun"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s, _) = appel(
        &app,
        "POST",
        "/api/v1/categories",
        js,
        Some(json!({"nom": "Électricité"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);

    // Texte libre (un bon de commande recopié) : lu par l'IA.
    let texte = "Commande du 12 mars\nMerci de livrer rapidement\n3 gaines ICTA 20\n100 chevilles de 8\nCordialement";
    let req = Request::post("/api/v1/import/fichier?nom=commande.txt")
        .header(header::AUTHORIZATION, format!("Bearer {j}"))
        .body(Body::from(texte))
        .expect("requête");
    let rep = app.clone().oneshot(req).await.expect("réponse");
    assert_eq!(rep.status(), StatusCode::OK);
    let v: Value =
        serde_json::from_slice(&rep.into_body().collect().await.expect("corps").to_bytes())
            .expect("json");
    assert_eq!(v["feuilles"][0]["nom"], "✨ Lu par l'IA");
    assert_eq!(v["feuille"], 0);
    assert_eq!(v["analyse"]["nb_articles"], 2);
    // La catégorie proposée réutilise celle qui existe (casse et accents ignorés).
    assert_eq!(v["apercu"][0]["categorie"], "Électricité");
    assert!(v["apercu"][1]["categorie"].is_null());
    let jeton_import = v["jeton"].as_str().expect("jeton").to_string();

    // L'IA range l'article qui n'a pas de catégorie.
    let (s, v) = appel(
        &app,
        "POST",
        "/api/v1/import/categories",
        js,
        Some(json!({"jeton": jeton_import, "feuille": 0})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["classes"], 1);
    assert_eq!(v["apercu"][1]["categorie"], "Visserie");
    assert_eq!(v["apercu"][0]["categorie"], "Électricité");

    let (s, r) = appel(
        &app,
        "POST",
        "/api/v1/import/appliquer",
        js,
        Some(json!({"jeton": jeton_import, "feuille": 0, "mode": "ajouter"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["crees"], 2);

    // Fiche d'après une référence fabricant (pas de code-barres : rien ne sort sur Internet).
    let (s, f) = appel(
        &app,
        "POST",
        "/api/v1/ia/fiche",
        js,
        Some(json!({"reference": "LEG-406773"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{f}");
    assert_eq!(f["nom"], "Disjoncteur Legrand DX3 16 A");
    assert_eq!(f["categorie"], "Électricité");
    assert_eq!(f["categorie_existe"], true);
    assert_eq!(f["unite"], "pièce");
    assert!(f["champs"]
        .as_array()
        .expect("champs")
        .iter()
        .any(|c| c["cle"] == "Référence fabricant" && c["valeur"] == "406773"));
    assert_eq!(f["images"].as_array().map(Vec::len), Some(0));
    // Code interne Scantock : rien n'est cherché, même avec l'IA configurée.
    let (_, f) = appel(
        &app,
        "POST",
        "/api/v1/ia/fiche",
        js,
        Some(json!({"reference": "STK-000042"})),
    )
    .await;
    assert_eq!(f["nom"], "");
    assert_eq!(f["ia"], false);
    // Même recherche depuis un poste de scan (téléphone sans compte).
    let (s, poste) = appel(
        &app,
        "POST",
        "/api/v1/postes-scan",
        js,
        Some(json!({"nom": "Atelier"})),
    )
    .await;
    assert!(s.is_success(), "{poste}");
    let jp = poste["jeton"].as_str().expect("jeton du poste").to_string();
    let (s, f) = appel(
        &app,
        "POST",
        &format!("/api/v1/scan-distant/{jp}/fiche"),
        None,
        Some(json!({"reference": "LEG-406773"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{f}");
    assert_eq!(f["nom"], "Disjoncteur Legrand DX3 16 A");
    let (s, _) = appel(
        &app,
        "POST",
        "/api/v1/scan-distant/inconnu/fiche",
        None,
        Some(json!({"reference": "x"})),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // La clé de recherche Internet reste secrète.
    let (_, r) = appel(
        &app,
        "PUT",
        "/api/v1/reglages",
        js,
        Some(json!({"web_fournisseur": "serper", "web_cle": "k"})),
    )
    .await;
    assert_ne!(r["web_cle"], "k");
}

#[tokio::test]
async fn pas_deux_articles_du_meme_nom() {
    let app = app().await;
    let j = installer(&app).await;
    let j = Some(j.as_str());

    let (s, p) = appel(
        &app,
        "POST",
        "/api/v1/produits",
        j,
        Some(json!({"code": "111", "nom": "Vis inox 4x40"})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED, "{p}");
    let id = p["id"].as_i64().expect("id");

    // Même nom (casse, accents, espaces près), autre code : refusé.
    let (s, v) = appel(
        &app,
        "POST",
        "/api/v1/produits",
        j,
        Some(json!({"code": "222", "nom": "  VIS INOX  4x40 "})),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT, "{v}");
    assert_eq!(v["code"], "nom_existant");
    assert_eq!(v["produit_id"], id);

    // Le code scanné s'ajoute à l'article existant.
    let (s, v) = appel(
        &app,
        "POST",
        &format!("/api/v1/produits/{id}/codes"),
        j,
        Some(json!({"code": "222"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s, v) = appel(&app, "GET", "/api/v1/produits/code/222", j, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["id"], id);
}

#[tokio::test]
async fn bon_de_livraison_lu_rapproche_et_entre_en_stock() {
    let port = fausse_ia().await;
    let app = app().await;
    let j = installer(&app).await;
    let js = Some(j.as_str());

    // Sans IA : message clair.
    let req = Request::post("/api/v1/livraison/lire?nom=bon.txt")
        .header(header::AUTHORIZATION, format!("Bearer {j}"))
        .body(Body::from("bon"))
        .expect("requête");
    let rep = app.clone().oneshot(req).await.expect("réponse");
    assert_eq!(rep.status(), StatusCode::BAD_REQUEST);

    let (s, _) = appel(
        &app,
        "PUT",
        "/api/v1/reglages",
        js,
        Some(json!({"ia_url": format!("http://127.0.0.1:{port}/v1"), "ia_modele": "test"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    // Article déjà en stock, enregistré avec la référence fournisseur comme code.
    let (s, existant) = appel(
        &app,
        "POST",
        "/api/v1/produits",
        js,
        Some(json!({"code": "F25-740", "nom": "Plaque Formalu 2,5", "quantite": 4})),
    )
    .await;
    assert_eq!(s, StatusCode::CREATED);
    let id_existant = existant["id"].as_i64().expect("id");

    let req = Request::post("/api/v1/livraison/lire?nom=bon.txt")
        .header(header::AUTHORIZATION, format!("Bearer {j}"))
        .body(Body::from("Bon de livraison GT/OUT/02430 ..."))
        .expect("requête");
    let rep = app.clone().oneshot(req).await.expect("réponse");
    assert_eq!(rep.status(), StatusCode::OK);
    let octets = rep.into_body().collect().await.expect("corps").to_bytes();
    let bon: Value = serde_json::from_slice(&octets).expect("json");
    assert_eq!(bon["numero"], "GT/OUT/02430");
    let lignes = bon["lignes"].as_array().expect("lignes");
    assert_eq!(lignes.len(), 3);
    assert_eq!(lignes[0]["reference"], "F20-740");
    assert!(lignes[0]["correspondance"].is_null());
    assert_eq!(lignes[1]["correspondance"]["id"], id_existant);
    assert_eq!(lignes[1]["correspondance"]["par"], "code");
    assert_eq!(lignes[2]["frais"], true);

    let (s, r) = appel(
        &app,
        "POST",
        "/api/v1/livraison/appliquer",
        js,
        Some(
            json!({"fournisseur": "Gammatec", "numero": "GT/OUT/02430", "lignes": [
                {"quantite": 1, "nouveau": {"nom": "Formalu Evolution naturel mat 2 mm 1000 × 500",
                 "reference": "F20-740", "unite": "plaque", "categorie": "Plaques"}},
                {"quantite": 2, "produit_id": id_existant}
            ]}),
        ),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["crees"], 1);
    assert_eq!(r["entrees"], 2);
    assert_eq!(r["erreurs"], json!([]));

    let (_, p) = appel(
        &app,
        "GET",
        &format!("/api/v1/produits/{id_existant}"),
        js,
        None,
    )
    .await;
    assert_eq!(p["quantite"], 6.0);
    let (s, nouveau) = appel(&app, "GET", "/api/v1/produits/code/F20-740", js, None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(nouveau["quantite"], 1.0);
    assert_eq!(nouveau["unite"], "plaque");
    assert_eq!(nouveau["categorie_nom"], "Plaques");
    assert!(nouveau["champs"].to_string().contains("Gammatec"));
    let (_, m) = appel(&app, "GET", "/api/v1/mouvements", js, None).await;
    assert!(m
        .to_string()
        .contains("Bon de livraison GT/OUT/02430 (Gammatec)"));

    // Le même bon validé une deuxième fois ne crée pas de doublon.
    let (_, r) = appel(
        &app,
        "POST",
        "/api/v1/livraison/appliquer",
        js,
        Some(json!({"lignes": [{"quantite": 1, "nouveau": {"nom": "Formalu Evolution naturel mat 2 mm 1000 × 500", "reference": "F20-740"}}]})),
    )
    .await;
    assert_eq!(r["crees"], 0);
    let (_, nouveau) = appel(&app, "GET", "/api/v1/produits/code/F20-740", js, None).await;
    assert_eq!(nouveau["quantite"], 2.0);
}

#[tokio::test]
async fn consignes_maison_et_rapprochement_par_l_ia() {
    let port = fausse_ia().await;
    let app = app().await;
    let j = installer(&app).await;
    let js = Some(j.as_str());
    let (s, v) = appel(
        &app,
        "PUT",
        "/api/v1/reglages",
        js,
        Some(json!({"ia_url": format!("http://127.0.0.1:{port}/v1"), "ia_modele": "test",
                    "ia_consignes": "Plaques de gravure : 1,5 mm = 1,6 mm. « Noir / Blanc » = fond noir, écriture blanche."})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(v["ia_consignes"]
        .as_str()
        .unwrap_or("")
        .contains("fond noir"));
    // Article proche (autre épaisseur, nom différent) : ni le code ni le nom ne correspondent.
    let (_, proche) = appel(
        &app,
        "POST",
        "/api/v1/produits",
        js,
        Some(json!({"nom": "Formalu Evolution naturel mat 2,1 mm", "quantite": 1})),
    )
    .await;
    let req = Request::post("/api/v1/livraison/lire?nom=bon.txt")
        .header(header::AUTHORIZATION, format!("Bearer {j}"))
        .body(Body::from("Bon de livraison"))
        .expect("requête");
    let rep = app.clone().oneshot(req).await.expect("réponse");
    assert_eq!(rep.status(), StatusCode::OK);
    let octets = rep.into_body().collect().await.expect("corps").to_bytes();
    let bon: Value = serde_json::from_slice(&octets).expect("json");
    let l = &bon["lignes"][0];
    assert_eq!(l["correspondance"]["id"], proche["id"], "{bon}");
    assert_eq!(l["correspondance"]["par"], "ia");
    assert!(bon["lignes"][2]["correspondance"].is_null());

    // Trop long : refusé.
    let (s, _) = appel(
        &app,
        "PUT",
        "/api/v1/reglages",
        js,
        Some(json!({"ia_consignes": "x".repeat(4001)})),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn modele_d_ia_retire_remplace_automatiquement() {
    let port = fausse_ia().await;
    let app = app().await;
    let j = installer(&app).await;
    let js = Some(j.as_str());
    let url = format!("http://127.0.0.1:{port}/v1");
    let (s, _) = appel(
        &app,
        "PUT",
        "/api/v1/reglages",
        js,
        Some(json!({"ia_url": url, "ia_modele": "retire", "ia_cle": "cle"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    // Liste des modèles disponibles (clé enregistrée réutilisée, modèles de voix écartés).
    let (s, v) = appel(
        &app,
        "POST",
        "/api/v1/ia/modeles",
        js,
        Some(json!({"url": url, "modele": "retire"})),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["modeles"], json!(["nouveau-modele", "test"]));
    assert_eq!(v["recommande"], "nouveau-modele");
    // Le modèle enregistré a été retiré : remplacé tout seul, et la demande aboutit.
    let (s, v) = appel(&app, "POST", "/api/v1/ia/tester", js, None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["modele"], "nouveau-modele");
    let (_, r) = appel(&app, "GET", "/api/v1/reglages", js, None).await;
    assert_eq!(r["ia_modele"], "nouveau-modele");
}
