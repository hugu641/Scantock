// Génère le guide d'utilisation PDF de Scantock avec de vraies captures d'écran.
//
// 1. Lancez un serveur VIERGE (données de démonstration créées par ce script) :
//      cargo run -p scantock-server -- --data-dir /tmp/scantock-guide --no-https --no-mdns \
//        --http-port 18080 --url-publique http://192.168.1.25:8443
// 2. Puis :  node docs/guide/generer.js [http://localhost:18080]
//
// Résultat : docs/guide/images/*.jpg et frontend/public/guide-scantock.pdf
// (servi par l'application : Réglages › À propos › Guide d'utilisation).
// Nécessite Playwright (préinstallé dans l'environnement de développement).

const { chromium, devices } = require("playwright");
const fs = require("fs");
const path = require("path");

const URL_SERVEUR = process.argv[2] || "http://localhost:18080";
const DOSSIER = __dirname;
const IMAGES = path.join(DOSSIER, "images");
const SORTIE = path.join(DOSSIER, "..", "..", "frontend", "public", "guide-scantock.pdf");
const PIN = "1234";

// ------------------------------------------------------------ Données de démo

async function appel(methode, chemin, jeton, corps) {
  const r = await fetch(`${URL_SERVEUR}/api/v1${chemin}`, {
    method: methode,
    headers: { "content-type": "application/json", ...(jeton ? { authorization: `Bearer ${jeton}` } : {}) },
    body: corps ? JSON.stringify(corps) : undefined,
  });
  const texte = await r.text();
  if (!r.ok) throw new Error(`${methode} ${chemin} : ${r.status} ${texte}`);
  return texte ? JSON.parse(texte) : null;
}

async function donneesDemo() {
  const statut = await appel("GET", "/statut");
  if (statut.initialise) throw new Error("Le serveur doit être vierge (nouveau --data-dir).");
  await appel("POST", "/installation", null, { nom: "Camille", pin: PIN, nom_entreprise: "Atelier Martin" });
  const { jeton } = await appel("POST", "/connexion", null, { utilisateur_id: 1, pin: PIN });
  await appel("PUT", "/moi/tutoriel", jeton, { vu: true });

  const cat = {};
  for (const [nom, couleur] of [["Plaques", "#0f766e"], ["Visserie", "#b45309"], ["Outillage", "#1d4ed8"], ["Consommables", "#7c3aed"]]) {
    cat[nom] = (await appel("POST", "/categories", jeton, { nom, couleur })).id;
  }
  const emp = {};
  for (const nom of ["Rack A1", "Rack A2", "Étagère B1", "Armoire C"]) emp[nom] = (await appel("POST", "/emplacements", jeton, { nom })).id;

  const produits = [
    ["3760123450011", "Plaque BA13 2500×1200", "Plaques", "Rack A1", 42, 10, "pièce"],
    ["3760123450028", "Plaque hydro BA13 H", "Plaques", "Rack A1", 6, 8, "pièce"],
    ["3760123450035", "Plaque OSB 18 mm", "Plaques", "Rack A2", 15, 5, "pièce"],
    ["3760123450042", "Vis placo 3,5×25 (boîte 1000)", "Visserie", "Étagère B1", 12, 4, "boîte"],
    ["3760123450059", "Chevilles nylon 8 mm (sac 100)", "Visserie", "Étagère B1", 3, 5, "sac"],
    ["3760123450066", "Rail R48 3 m", "Plaques", "Rack A2", 60, 20, "pièce"],
    ["3760123450073", "Visseuse sans fil 18 V", "Outillage", "Armoire C", 4, 2, "pièce"],
    ["3760123450080", "Bande à joint 150 m", "Consommables", "Étagère B1", 0, 3, "rouleau"],
    ["3760123450097", "Enduit à joint 25 kg", "Consommables", "Étagère B1", 9, 4, "sac"],
  ];
  const ids = {};
  for (const [code, nom, c, e, q, seuil, unite] of produits) {
    const p = await appel("POST", "/produits", jeton, {
      code, nom, categorie_id: cat[c], emplacement_id: emp[e], quantite: q, seuil_min: seuil, unite,
    });
    ids[code] = p.id;
  }
  await appel("POST", "/utilisateurs", jeton, { nom: "Julien", pin: "5678", role: "utilisateur" });
  const { jeton: j2 } = await appel("POST", "/connexion", null, { utilisateur_id: 2, pin: "5678" });
  await appel("PUT", "/moi/tutoriel", j2, { vu: true });
  await appel("POST", "/utilisateurs", jeton, { nom: "Comptabilité", pin: "4321", role: "lecture" });
  const mouvements = [
    [j2, "3760123450011", "sortie", 8, "Chantier Dupont"],
    [jeton, "3760123450066", "entree", 20, "Livraison"],
    [j2, "3760123450042", "sortie", 2, ""],
    [j2, "3760123450028", "sortie", 4, "Salle de bain"],
    [jeton, "3760123450035", "entree", 5, ""],
    [j2, "3760123450042", "sortie", 8, "Chantier Leroy"],
    [j2, "3760123450097", "sortie", 6, "Enduit façade"],
  ];
  for (const [j, code, type, quantite, note] of mouvements) {
    await appel("POST", `/produits/${ids[code]}/mouvements`, j, { type, quantite, note });
  }
  await appel("POST", "/postes-scan", jeton, { nom: "Atelier plaques" });
  return jeton;
}

// ------------------------------------------------------------ Captures

async function connecter(page) {
  await page.goto(URL_SERVEUR + "/");
  await page.waitForSelector(".pave, .grille-utilisateurs");
  const choix = page.locator(".tuile-utilisateur", { hasText: "Camille" });
  if (await choix.count()) await choix.first().click();
  await page.waitForSelector(".pave");
  for (const c of PIN) await page.getByRole("button", { name: c, exact: true }).click();
  await page.locator(".pave button").last().click();
  await page.waitForSelector(".application");
}

async function aller(page, route, attente = ".page") {
  await page.goto(`${URL_SERVEUR}/#/${route}`);
  await page.waitForSelector(attente);
  await page.waitForTimeout(700);
}

async function capturer(page, nom, cible) {
  const fichier = path.join(IMAGES, `${nom}.jpg`);
  // En-tête « collant » : il masquerait le haut des captures d'un élément.
  await page.addStyleTag({ content: ".entete{position:static!important}" });
  if (cible) await page.locator(cible).first().screenshot({ path: fichier, type: "jpeg", quality: 82 });
  else await page.screenshot({ path: fichier, type: "jpeg", quality: 82 });
}

async function captures(jeton) {
  fs.mkdirSync(IMAGES, { recursive: true });
  const navigateur = await chromium.launch();
  const pc = await navigateur.newContext({ viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1.5, locale: "fr-FR" });
  const page = await pc.newPage();

  await page.goto(URL_SERVEUR + "/");
  await page.waitForSelector(".grille-utilisateurs");
  await page.waitForTimeout(500);
  await capturer(page, "connexion", ".ecran-centre > div");
  await connecter(page);

  await aller(page, "", ".tuiles");
  await capturer(page, "accueil");
  await aller(page, "stock", ".carte-produit, .liste-produits");
  await capturer(page, "stock");
  await aller(page, "produit/nouveau", "form");
  await capturer(page, "nouveau-produit");
  await aller(page, "scanner", ".modes-scan");
  await page.locator(".modes-scan button", { hasText: "Retirer" }).click();
  await capturer(page, "scanner");
  await page.locator('[data-tuto="telephone"]').click();
  await page.waitForSelector(".modale-corps img");
  await page.waitForTimeout(800);
  await capturer(page, "appairage", ".modale-fond > *");
  await page.keyboard.press("Escape");
  await aller(page, "historique", ".liste-mouvements");
  await capturer(page, "historique");
  await aller(page, "etiquettes");
  await capturer(page, "etiquettes");
  await aller(page, "reglages", ".liste-postes .poste-scan");
  await capturer(page, "postes", "section:has(.liste-postes)");
  await capturer(page, "alertes", "section:has(.liste-postes) ~ section, section:has-text('Alertes')");
  await aller(page, "utilisateurs");
  await capturer(page, "utilisateurs");
  await aller(page, "manque", ".manque-resume .manque-chiffre");
  await capturer(page, "manque", ".page");
  await aller(page, "conseils", ".prevision");
  await capturer(page, "conseils", ".page");
  await aller(page, "reglages", ".sauvegardes-auto .ligne");
  await capturer(page, "sauvegardes", "section.carte:has(.sauvegardes-auto)");
  await capturer(page, "ia", "section.carte:has-text('Assistant IA')");

  // Assistant d'import sur un petit classeur CSV « en vrac ».
  await aller(page, "import", ".zone-depot");
  const csv = path.join(IMAGES, "..", "exemple-import.csv");
  await page.setInputFiles('input[type="file"]', csv);
  await page.waitForSelector(".liste-colonnes");
  await page.waitForTimeout(500);
  await capturer(page, "import", ".page-import section:nth-of-type(2)");

  // Tutoriel interactif.
  await aller(page, "", ".tuiles");
  await page.locator('[data-tuto="bouton-tuto"]').click();
  for (let i = 0; i < 3; i++) {
    await page.locator(".tuto-boutons .btn-primaire").click();
    await page.waitForTimeout(500);
  }
  await page.waitForTimeout(400);
  await capturer(page, "tutoriel");
  await page.keyboard.press("Escape");

  // Téléphone : poste de scan permanent.
  const postes = await appel("GET", "/postes-scan", jeton);
  const lien = `${URL_SERVEUR}/#/telecommande/${postes[0].jeton}`;
  const mobile = await navigateur.newContext({ ...devices["Pixel 7"], locale: "fr-FR" });
  const tel = await mobile.newPage();
  await tel.goto(lien);
  await tel.waitForSelector(".entete-telephone");
  await tel.waitForTimeout(600);
  await tel.keyboard.press("Escape");
  await tel.getByRole("button", { name: /Saisie manuelle/ }).click();
  await tel.locator(".modale-corps input").fill("3760123450011");
  await tel.locator(".modale-corps .btn-primaire").click();
  await tel.waitForSelector(".fiche-produit");
  await tel.locator(".qte-saisie").fill("2");
  await tel.locator(".btn-sortie").click();
  await tel.waitForSelector(".message-envoi");
  await tel.waitForTimeout(300);
  await tel.screenshot({ path: path.join(IMAGES, "telephone.jpg"), type: "jpeg", quality: 82 });

  // Affiche d'un poste de scan (aperçu avant impression).
  await aller(page, "reglages", ".liste-postes .poste-scan");
  await page.evaluate(() => { window.print = () => {}; });
  await page.getByRole("button", { name: "Imprimer l'affiche" }).click();
  await page.waitForTimeout(800);
  await page.emulateMedia({ media: "print" });
  await page.setViewportSize({ width: 900, height: 1200 });
  await capturer(page, "affiche");
  await navigateur.close();
}

// ------------------------------------------------------------ PDF

async function pdf() {
  const navigateur = await chromium.launch();
  const page = await navigateur.newPage();
  await page.goto("file://" + path.join(DOSSIER, "guide.html"));
  await page.waitForLoadState("networkidle");
  await page.pdf({
    path: SORTIE,
    format: "A4",
    printBackground: true,
    margin: { top: "16mm", bottom: "18mm", left: "16mm", right: "16mm" },
    displayHeaderFooter: true,
    headerTemplate: "<span></span>",
    footerTemplate:
      '<div style="font-size:8px;width:100%;text-align:center;color:#888;font-family:sans-serif">Guide Scantock — page <span class="pageNumber"></span> / <span class="totalPages"></span></div>',
  });
  await navigateur.close();
  console.log(`PDF : ${SORTIE} (${Math.round(fs.statSync(SORTIE).size / 1024)} Ko)`);
}

(async () => {
  if (!process.argv.includes("--pdf-seulement")) {
    const jeton = await donneesDemo();
    await captures(jeton);
  }
  await pdf();
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
