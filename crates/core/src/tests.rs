//! Tests unitaires de la logique de stock.

use crate::modeles::*;
use crate::{Base, Erreur};

async fn base() -> Base {
    Base::en_memoire().await.expect("base en mémoire")
}

async fn produit(base: &Base, code: &str, quantite: f64) -> Produit {
    base.creer_produit(
        &DonneesProduit {
            code: Some(code.into()),
            nom: format!("Produit {code}"),
            quantite: Some(quantite),
            seuil_min: Some(2.0),
            prix_achat: Some(1.5),
            ..Default::default()
        },
        None,
    )
    .await
    .expect("création produit")
}

fn demande(t: TypeMouvement, q: f64) -> DemandeMouvement {
    DemandeMouvement {
        type_mouvement: t,
        quantite: q,
        emplacement_id: None,
        note: None,
    }
}

#[tokio::test]
async fn creation_avec_stock_initial() {
    let b = base().await;
    let p = produit(&b, "123", 5.0).await;
    assert_eq!(p.quantite, 5.0);
    assert_eq!(p.codes, vec!["123".to_string()]);
    let h = b.mouvements(&FiltreMouvements::default()).await.unwrap();
    assert_eq!(h.total, 1);
    assert_eq!(h.mouvements[0].type_mouvement, "entree");
    assert_eq!(h.mouvements[0].note, "Stock initial");
}

#[tokio::test]
async fn entree_augmente_le_stock() {
    let b = base().await;
    let p = produit(&b, "A", 1.0).await;
    let (m, p) = b
        .enregistrer_mouvement(p.id, &demande(TypeMouvement::Entree, 2.5), None)
        .await
        .unwrap();
    assert_eq!(p.quantite, 3.5);
    assert_eq!(m.stock_avant, 1.0);
    assert_eq!(m.stock_apres, 3.5);
}

#[tokio::test]
async fn sortie_diminue_le_stock() {
    let b = base().await;
    let p = produit(&b, "A", 10.0).await;
    let (_, p) = b
        .enregistrer_mouvement(p.id, &demande(TypeMouvement::Sortie, 4.0), None)
        .await
        .unwrap();
    assert_eq!(p.quantite, 6.0);
    // Sortie de la totalité : autorisée, le stock tombe à zéro.
    let (_, p) = b
        .enregistrer_mouvement(p.id, &demande(TypeMouvement::Sortie, 6.0), None)
        .await
        .unwrap();
    assert_eq!(p.quantite, 0.0);
}

#[tokio::test]
async fn stock_insuffisant_refuse() {
    let b = base().await;
    let p = produit(&b, "A", 3.0).await;
    let err = b
        .enregistrer_mouvement(p.id, &demande(TypeMouvement::Sortie, 3.5), None)
        .await
        .unwrap_err();
    assert!(matches!(err, Erreur::StockInsuffisant { .. }));
    assert!(err.to_string().contains("Stock insuffisant"));
    // Le stock et l'historique sont inchangés.
    assert_eq!(b.produit(p.id).await.unwrap().quantite, 3.0);
    assert_eq!(
        b.mouvements(&FiltreMouvements::default())
            .await
            .unwrap()
            .total,
        1
    );
}

#[tokio::test]
async fn quantites_invalides_refusees() {
    let b = base().await;
    let p = produit(&b, "A", 3.0).await;
    for q in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(b
            .enregistrer_mouvement(p.id, &demande(TypeMouvement::Entree, q), None)
            .await
            .is_err());
    }
}

#[tokio::test]
async fn decimales_sans_erreur_d_arrondi() {
    let b = base().await;
    let p = produit(&b, "A", 0.0).await;
    b.enregistrer_mouvement(p.id, &demande(TypeMouvement::Entree, 0.1), None)
        .await
        .unwrap();
    let (_, p) = b
        .enregistrer_mouvement(p.id, &demande(TypeMouvement::Entree, 0.2), None)
        .await
        .unwrap();
    assert_eq!(p.quantite, 0.3);
    let (_, p) = b
        .enregistrer_mouvement(p.id, &demande(TypeMouvement::Sortie, 0.3), None)
        .await
        .unwrap();
    assert_eq!(p.quantite, 0.0);
}

#[tokio::test]
async fn inventaire_fixe_la_quantite() {
    let b = base().await;
    let p = produit(&b, "A", 7.0).await;
    let (m, p) = b
        .enregistrer_mouvement(p.id, &demande(TypeMouvement::Inventaire, 4.0), None)
        .await
        .unwrap();
    assert_eq!(p.quantite, 4.0);
    assert_eq!(m.stock_avant, 7.0);
    assert_eq!(m.stock_apres, 4.0);
    // Inventaire à zéro autorisé.
    let (_, p) = b
        .enregistrer_mouvement(p.id, &demande(TypeMouvement::Inventaire, 0.0), None)
        .await
        .unwrap();
    assert_eq!(p.quantite, 0.0);
    assert!(p.stock_bas);
}

#[tokio::test]
async fn transfert_change_l_emplacement() {
    let b = base().await;
    let e1 = b
        .creer_emplacement(&NouvelEmplacement {
            nom: "Étagère A".into(),
            description: None,
        })
        .await
        .unwrap();
    let e2 = b
        .creer_emplacement(&NouvelEmplacement {
            nom: "Réserve".into(),
            description: None,
        })
        .await
        .unwrap();
    let mut d = DonneesProduit {
        code: Some("T".into()),
        nom: "Vis".into(),
        quantite: Some(3.0),
        emplacement_id: Some(e1.id),
        ..Default::default()
    };
    let p = b.creer_produit(&d, None).await.unwrap();
    let mut dm = demande(TypeMouvement::Transfert, 0.0);
    dm.emplacement_id = Some(e2.id);
    let (m, p) = b.enregistrer_mouvement(p.id, &dm, None).await.unwrap();
    assert_eq!(p.emplacement_id, Some(e2.id));
    assert_eq!(p.quantite, 3.0);
    assert_eq!(m.emplacement_source.as_deref(), Some("Étagère A"));
    assert_eq!(m.emplacement_dest.as_deref(), Some("Réserve"));
    // Même emplacement : refusé.
    assert!(b.enregistrer_mouvement(p.id, &dm, None).await.is_err());
    // Évite un avertissement « variable inutilement mutable ».
    d.nom.clear();
}

#[tokio::test]
async fn codes_multiples_et_recherche() {
    let b = base().await;
    let p = b
        .creer_produit(
            &DonneesProduit {
                code: Some("3017620422003".into()),
                codes_secondaires: Some(vec!["STK-000099".into(), " INT-7 ".into()]),
                nom: "Pâte à tartiner".into(),
                ..Default::default()
            },
            None,
        )
        .await
        .unwrap();
    assert_eq!(p.codes.len(), 3);
    let trouve = b.produit_par_code("INT-7").await.unwrap().unwrap();
    assert_eq!(trouve.id, p.id);
    assert!(b.produit_par_code("inconnu").await.unwrap().is_none());

    // Un autre produit ne peut pas réutiliser un de ces codes.
    let err = b
        .creer_produit(
            &DonneesProduit {
                code: Some("STK-000099".into()),
                nom: "Autre".into(),
                ..Default::default()
            },
            None,
        )
        .await
        .unwrap_err();
    assert!(matches!(err, Erreur::Conflit(_)));

    // Recherche texte (avec caractère spécial LIKE).
    let r = b
        .produits(&FiltreProduits {
            q: Some("tartiner".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(r.len(), 1);
    let r = b
        .produits(&FiltreProduits {
            q: Some("%".into()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(r.is_empty());
}

#[tokio::test]
async fn code_interne_genere_automatiquement() {
    let b = base().await;
    let p1 = b
        .creer_produit(
            &DonneesProduit {
                nom: "Sans code".into(),
                ..Default::default()
            },
            None,
        )
        .await
        .unwrap();
    assert_eq!(p1.code, "STK-000001");
    // Un code saisi à la main est sauté par le compteur.
    produit(&b, "STK-000002", 0.0).await;
    let p3 = b
        .creer_produit(
            &DonneesProduit {
                nom: "Sans code 2".into(),
                ..Default::default()
            },
            None,
        )
        .await
        .unwrap();
    assert_eq!(p3.code, "STK-000003");
}

#[tokio::test]
async fn filtre_stock_bas_et_tableau_de_bord() {
    let b = base().await;
    produit(&b, "A", 1.0).await; // sous le seuil (2)
    produit(&b, "B", 10.0).await;
    let bas = b
        .produits(&FiltreProduits {
            stock_bas: Some(true),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(bas.len(), 1);
    assert_eq!(bas[0].code, "A");
    let t = b.tableau_de_bord().await.unwrap();
    assert_eq!(t.nb_produits, 2);
    assert_eq!(t.nb_stock_bas, 1);
    assert_eq!(t.valeur_stock, 16.5);
}

#[tokio::test]
async fn utilisateurs_pin_et_sessions() {
    let b = base().await;
    assert_eq!(b.nombre_utilisateurs().await.unwrap(), 0);
    let admin = b
        .creer_utilisateur(&DonneesUtilisateur {
            restreint: None,
            emplacements: None,
            nom: "Alice".into(),
            pin: Some("1234".into()),
            role: Role::Admin,
        })
        .await
        .unwrap();
    assert!(matches!(
        b.verifier_pin(admin.id, "0000").await,
        Err(Erreur::PinIncorrect)
    ));
    let u = b.verifier_pin(admin.id, "1234").await.unwrap();
    let jeton = b.ouvrir_session(u.id).await.unwrap();
    assert_eq!(b.session(&jeton).await.unwrap().nom, "Alice");
    b.fermer_session(&jeton).await.unwrap();
    assert!(b.session(&jeton).await.is_err());
    // PIN invalide.
    assert!(b
        .creer_utilisateur(&DonneesUtilisateur {
            restreint: None,
            emplacements: None,
            nom: "Bob".into(),
            pin: Some("12a4".into()),
            role: Role::Utilisateur,
        })
        .await
        .is_err());
    // Le dernier administrateur ne peut être ni supprimé ni rétrogradé.
    assert!(b.supprimer_utilisateur(admin.id).await.is_err());
    assert!(b
        .modifier_utilisateur(
            admin.id,
            &DonneesUtilisateur {
                restreint: None,
                emplacements: None,
                nom: "Alice".into(),
                pin: None,
                role: Role::Lecture
            }
        )
        .await
        .is_err());
}

#[tokio::test]
async fn csv_aller_retour() {
    let b = base().await;
    let cat = b
        .creer_categorie(&NouvelleCategorie {
            nom: "Visserie".into(),
            couleur: None,
        })
        .await
        .unwrap();
    b.creer_produit(
        &DonneesProduit {
            code: Some("V1".into()),
            nom: "Vis 4x40; inox".into(),
            categorie_id: Some(cat.id),
            quantite: Some(12.5),
            prix_achat: Some(0.05),
            champs: Some(vec![Champ {
                cle: "Fournisseur".into(),
                valeur: "Würth".into(),
            }]),
            ..Default::default()
        },
        None,
    )
    .await
    .unwrap();
    let csv = b.exporter_produits_csv().await.unwrap();
    assert!(csv.starts_with('\u{feff}'));
    assert!(csv.contains("12,5"));
    assert!(csv.contains("\"Vis 4x40; inox\""));

    // Import dans une base vide : le produit, la catégorie et les champs sont recréés.
    let b2 = base().await;
    let r = b2.importer_produits_csv(&csv, None).await.unwrap();
    assert_eq!(r.crees, 1, "{:?}", r.erreurs);
    let p = b2.produit_par_code("V1").await.unwrap().unwrap();
    assert_eq!(p.quantite, 12.5);
    assert_eq!(p.categorie_nom.as_deref(), Some("Visserie"));
    assert_eq!(p.champs[0].valeur, "Würth");

    // Réimport avec une quantité différente : mouvement d'inventaire.
    let csv2 = "code;nom;quantite\nV1;;20\n;Nouveau;3\n";
    let r = b2.importer_produits_csv(csv2, None).await.unwrap();
    assert_eq!((r.crees, r.modifies), (1, 1), "{:?}", r.erreurs);
    let p = b2.produit_par_code("V1").await.unwrap().unwrap();
    assert_eq!(p.quantite, 20.0);
    assert_eq!(p.nom, "Vis 4x40; inox");
}

#[tokio::test]
async fn sauvegarde_et_restauration() {
    let dir = std::env::temp_dir().join(format!("scantock-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let b = Base::ouvrir(&dir.join("a.db")).await.unwrap();
    b.creer_utilisateur(&DonneesUtilisateur {
        restreint: None,
        emplacements: None,
        nom: "Admin".into(),
        pin: Some("1234".into()),
        role: Role::Admin,
    })
    .await
    .unwrap();
    produit(&b, "SAUVE", 4.0).await;
    let fichier = dir.join("sauvegarde.db");
    b.sauvegarder(&fichier).await.unwrap();

    let b2 = Base::ouvrir(&dir.join("b.db")).await.unwrap();
    produit(&b2, "AUTRE", 1.0).await;
    b2.restaurer(&fichier).await.unwrap();
    assert!(b2.produit_par_code("SAUVE").await.unwrap().is_some());
    assert!(b2.produit_par_code("AUTRE").await.unwrap().is_none());
    assert_eq!(b2.nombre_utilisateurs().await.unwrap(), 1);

    // Un fichier quelconque est refusé.
    let faux = dir.join("faux.db");
    std::fs::write(&faux, b"pas une base").unwrap();
    assert!(b2.restaurer(&faux).await.is_err());
    b.fermer().await;
    b2.fermer().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nombres_francais() {
    use crate::echanges::{lire_nombre, nombre_fr};
    assert_eq!(nombre_fr(12.5), "12,5");
    assert_eq!(nombre_fr(3.0), "3");
    assert_eq!(lire_nombre("1 234,5"), Some(1234.5));
    assert_eq!(lire_nombre("1.234,5"), Some(1234.5));
    assert_eq!(lire_nombre("0.25"), Some(0.25));
    assert_eq!(lire_nombre("abc"), None);
}

#[tokio::test]
async fn acces_limite_par_emplacement() {
    let b = base().await;
    let mut ids = Vec::new();
    for nom in ["A", "B", "C"] {
        let e = b
            .creer_emplacement(&NouvelEmplacement {
                nom: nom.into(),
                description: None,
            })
            .await
            .unwrap();
        ids.push(e.id);
        b.creer_produit(
            &DonneesProduit {
                code: Some(format!("P-{nom}")),
                nom: format!("Produit {nom}"),
                quantite: Some(1.0),
                seuil_min: Some(2.0),
                emplacement_id: Some(e.id),
                ..Default::default()
            },
            None,
        )
        .await
        .unwrap();
    }
    let u = b
        .creer_utilisateur(&DonneesUtilisateur {
            nom: "Camille".into(),
            pin: Some("1234".into()),
            role: Role::Utilisateur,
            restreint: Some(true),
            emplacements: Some(vec![ids[0], ids[1]]),
        })
        .await
        .unwrap();
    assert!(u.restreint);
    assert_eq!(u.emplacements, vec![ids[0], ids[1]]);
    let portee = u.portee().expect("accès limité");

    let visibles = b
        .produits(&FiltreProduits {
            portee: Some(portee.clone()),
            ..Default::default()
        })
        .await
        .unwrap();
    assert_eq!(visibles.len(), 2);
    assert!(u.peut_voir(Some(ids[0])));
    assert!(!u.peut_voir(Some(ids[2])));
    assert!(!u.peut_voir(None));

    // Tableau de bord limité aux emplacements autorisés.
    let t = b.tableau_de_bord_pour(Some(portee)).await.unwrap();
    assert_eq!(t.nb_produits, 2);
    assert_eq!(t.nb_stock_bas, 2);
    assert_eq!(b.tableau_de_bord().await.unwrap().nb_produits, 3);

    // Accès limité sans aucun emplacement : on ne voit rien (et non « tout »).
    let vide = b
        .produits(&FiltreProduits {
            portee: Some(vec![]),
            ..Default::default()
        })
        .await
        .unwrap();
    assert!(vide.is_empty());

    // L'administrateur n'est jamais limité, même si le drapeau est posé.
    let admin = b
        .creer_utilisateur(&DonneesUtilisateur {
            nom: "Admin".into(),
            pin: Some("1234".into()),
            role: Role::Admin,
            restreint: Some(true),
            emplacements: Some(vec![]),
        })
        .await
        .unwrap();
    assert!(admin.portee().is_none());

    // Supprimer un emplacement autorisé ne donne pas un accès complet.
    b.supprimer_emplacement(ids[0]).await.unwrap();
    b.supprimer_emplacement(ids[1]).await.unwrap();
    let u = b.utilisateur(u.id).await.unwrap();
    assert!(u.restreint);
    assert_eq!(u.portee(), Some(vec![]));
}

#[tokio::test]
async fn previsions_de_consommation() {
    let b = base().await;
    let rapide = produit(&b, "RAPIDE", 10.0).await;
    let lent = produit(&b, "LENT", 500.0).await;
    produit(&b, "INERTE", 5.0).await;
    // 30 unités sorties récemment sur « rapide », 1 sur « lent ».
    b.enregistrer_mouvement(rapide.id, &demande(TypeMouvement::Entree, 20.0), None)
        .await
        .unwrap();
    b.enregistrer_mouvement(rapide.id, &demande(TypeMouvement::Sortie, 28.0), None)
        .await
        .unwrap();
    b.enregistrer_mouvement(lent.id, &demande(TypeMouvement::Sortie, 1.0), None)
        .await
        .unwrap();
    let p = b.previsions(None).await.unwrap();
    // Seuls les articles qui bougent (ou sont à surveiller) apparaissent.
    assert!(p
        .iter()
        .all(|x| x.nom != "Produit INERTE" || x.niveau != crate::previsions::Niveau::Ok));
    let r = p.iter().find(|x| x.produit_id == rapide.id).unwrap();
    assert_eq!(r.sorties, 28.0);
    assert!(
        r.par_jour > 3.0,
        "historique court : divisé par 7 jours au plus"
    );
    assert_eq!(r.niveau, crate::previsions::Niveau::Urgent);
    assert!(r.a_racheter > 0.0);
    // Le plus urgent vient en premier ; « lent » n'est pas urgent.
    assert_eq!(p[0].produit_id, rapide.id);
    let l = p.iter().find(|x| x.produit_id == lent.id).unwrap();
    assert_eq!(l.niveau, crate::previsions::Niveau::Ok);
    assert_eq!(l.a_racheter, 0.0);
}

#[tokio::test]
async fn les_reglages_de_l_assistant_ia_sont_acceptes() {
    let b = base().await;
    let mut v = std::collections::BTreeMap::new();
    v.insert("ia_url".to_string(), "https://exemple.fr/v1".to_string());
    v.insert("ia_modele".to_string(), "mon-modele".to_string());
    v.insert("ia_cle".to_string(), "secret".to_string());
    v.insert("recherche_code".to_string(), "0".to_string());
    b.modifier_reglages(&v).await.unwrap();
    assert_eq!(b.reglages().await.unwrap()["ia_modele"], "mon-modele");
}

#[tokio::test]
async fn pas_de_doublon_de_nom_meme_avec_un_autre_code() {
    let b = base().await;
    let vis = b
        .creer_produit(
            &DonneesProduit {
                code: Some("111".into()),
                nom: "Vis inox 4x40".into(),
                ..Default::default()
            },
            None,
        )
        .await
        .expect("création");
    // Même nom (casse, accents et espaces près), autre code : refusé.
    let e = b
        .creer_produit(
            &DonneesProduit {
                code: Some("222".into()),
                nom: "  vis  INOX 4X40 ".into(),
                ..Default::default()
            },
            None,
        )
        .await
        .expect_err("doublon");
    assert!(
        matches!(e, Erreur::NomExistant { id, .. } if id == vis.id),
        "{e}"
    );
    // Renommer un autre article avec ce nom : refusé aussi.
    let autre = produit(&b, "333", 1.0).await;
    let e = b
        .modifier_produit(
            autre.id,
            &DonneesProduit {
                nom: "Vis inox 4x40".into(),
                ..Default::default()
            },
        )
        .await
        .expect_err("renommage en doublon");
    assert!(matches!(e, Erreur::NomExistant { .. }));
    // Le nouveau code s'ajoute à l'article existant.
    let p = b.ajouter_code(vis.id, "222").await.expect("ajout du code");
    assert_eq!(p.codes, vec!["111".to_string(), "222".to_string()]);
    assert_eq!(b.produit_par_code("222").await.unwrap().unwrap().id, vis.id);
    // Code déjà pris par un autre article : refusé.
    assert!(b.ajouter_code(vis.id, "333").await.is_err());

    // Import : même nom, code inconnu → pas de nouvel article, le code s'ajoute.
    let r = b
        .importer_lignes(
            vec![crate::echanges::LigneImport {
                code: Some("444".into()),
                nom: "VIS INOX 4x40".into(),
                description: None,
                categorie: None,
                emplacement: None,
                unite: None,
                quantite: Some(5.0),
                seuil: None,
                prix: None,
                codes: None,
                champs: None,
            }],
            crate::echanges::ModeQuantite::Ajouter,
            None,
        )
        .await
        .expect("import");
    assert_eq!((r.crees, r.modifies), (0, 1), "{:?}", r.erreurs);
    let p = b.produit(vis.id).await.unwrap();
    assert_eq!(
        p.codes,
        vec!["111".to_string(), "222".to_string(), "444".to_string()]
    );
    assert_eq!(p.quantite, 5.0);
}
