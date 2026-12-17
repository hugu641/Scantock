// Alerte « maison » de l'application PC : dessinée par Scantock (pas une notification
// Windows), elle s'affiche même en mode « Ne pas déranger ».
// Données reçues dans l'adresse : ?d={"alertes":[{id, nom, quantite, seuil, unite, rupture}]}

const DUREE_MS = 10000;
const invoke = (commande, args) => window.__TAURI_INTERNALS__.invoke(commande, args);

const SVG = {
  logo: '<svg viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M21 8 12 3 3 8v8l9 5 9-5zM3 8l9 5 9-5M12 13v8"/></svg>',
  fermer: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><path d="M18 6 6 18M6 6l12 12"/></svg>',
  rupture: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 8 12 3 3 8v8l9 5 9-5zM3 8l9 5 9-5M12 13v8"/><path d="m15.5 15.5 5 5M20.5 15.5l-5 5"/></svg>',
  bas: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0z"/><path d="M12 9v4M12 17h.01"/></svg>',
};

function el(balise, classe, texte) {
  const e = document.createElement(balise);
  if (classe) e.className = classe;
  if (texte !== undefined) e.textContent = texte;
  return e;
}

function svg(nom) {
  const s = el("span");
  s.innerHTML = SVG[nom]; // contenu constant défini ci-dessus
  return s.firstChild;
}

function nombre(n) {
  return new Intl.NumberFormat("fr-FR", { maximumFractionDigits: 3 }).format(n);
}

function quantite(a) {
  return a.rupture ? "Plus rien en stock" : `Plus que ${nombre(a.quantite)} ${a.unite}`.trim();
}

let donnees = { alertes: [] };
try {
  donnees = JSON.parse(new URLSearchParams(location.search).get("d") || "{}");
} catch {
  /* données illisibles : carte vide */
}
const alertes = Array.isArray(donnees.alertes) ? donnees.alertes : [];
const ruptures = alertes.filter((a) => a.rupture).length;
const carte = document.getElementById("carte");

let ferme = false;
function fermer() {
  if (ferme) return;
  ferme = true;
  carte.classList.add("sortie");
  setTimeout(() => invoke("fermer_fenetre", { etiquette: "alerte" }), 200);
}

async function ouvrir(route) {
  try {
    await invoke("ouvrir_principale", { route });
  } finally {
    fermer();
  }
}

// En-tête : logo, nom de l'application, moment, bouton fermer.
const entete = el("div", "entete");
const logo = el("span", "logo");
logo.appendChild(svg("logo"));
entete.append(logo, el("b", null, "Scantock"), el("span", null, "· à l'instant"), el("span", "espace"));
const boutonFermer = el("button", "fermer");
boutonFermer.title = "Fermer";
boutonFermer.setAttribute("aria-label", "Fermer");
boutonFermer.appendChild(svg("fermer"));
boutonFermer.addEventListener("click", (e) => {
  e.stopPropagation();
  fermer();
});
entete.appendChild(boutonFermer);

const contenu = el("div", "contenu");
const actions = el("div", "actions");
const voir = el("button", "btn principal");
const liste = el("button", "btn", "Tout ce qui manque");
liste.addEventListener("click", () => ouvrir("/manque"));

if (alertes.length <= 1) {
  // Une seule alerte : carte détaillée.
  const a = alertes[0] || { nom: "", quantite: 0, seuil: 0, unite: "", rupture: false };
  const picto = el("div", `pictogramme${a.rupture ? " rupture" : ""}`);
  picto.appendChild(svg(a.rupture ? "rupture" : "bas"));
  const textes = el("div", "textes");
  textes.append(
    el("div", `titre ${a.rupture ? "rupture" : "bas"}`, a.rupture ? "Rupture de stock" : "Stock bas"),
    el("div", "nom", a.nom),
    el("div", "detail", `${quantite(a)} · seuil ${nombre(a.seuil)}`),
  );
  textes.querySelector(".nom").title = a.nom;
  contenu.append(picto, textes);
  voir.textContent = "Voir l'article";
  voir.addEventListener("click", () => ouvrir(a.id ? `/produit/${a.id}` : "/manque"));
  actions.append(voir, liste);
} else {
  // Plusieurs alertes rapprochées : une seule carte qui les regroupe.
  const picto = el("div", `pictogramme${ruptures ? " rupture" : ""}`);
  picto.appendChild(svg(ruptures ? "rupture" : "bas"));
  const textes = el("div", "textes");
  const titre = ruptures
    ? `${alertes.length} articles à réapprovisionner`
    : `${alertes.length} articles en stock bas`;
  textes.appendChild(el("div", `titre ${ruptures ? "rupture" : "bas"}`, titre));
  const ul = el("ul", "liste");
  for (const a of alertes.slice(0, 4)) {
    const li = el("li");
    li.title = a.nom;
    li.append(el("span", `point${a.rupture ? " rupture" : ""}`), el("span", "n", a.nom), el("span", `q${a.rupture ? " rupture" : ""}`, a.rupture ? "rupture" : `${nombre(a.quantite)} ${a.unite}`.trim()));
    li.addEventListener("click", () => ouvrir(a.id ? `/produit/${a.id}` : "/manque"));
    ul.appendChild(li);
  }
  textes.appendChild(ul);
  if (alertes.length > 4) textes.appendChild(el("div", "plus", `et ${alertes.length - 4} autre(s)…`));
  contenu.append(picto, textes);
  voir.textContent = "Voir la liste";
  voir.addEventListener("click", () => ouvrir("/manque"));
  const plusTard = el("button", "btn", "Plus tard");
  plusTard.addEventListener("click", fermer);
  actions.append(voir, plusTard);
}

const barre = el("div", `barre${ruptures ? " rupture" : ""}`);
carte.append(entete, contenu, actions, barre);

// Compte à rebours : la barre se vide en 10 s ; il s'arrête tant que la souris est dessus.
let restant = DUREE_MS;
let precedent = performance.now();
let enPause = false;
carte.addEventListener("mouseenter", () => (enPause = true));
carte.addEventListener("mouseleave", () => {
  enPause = false;
  precedent = performance.now();
});
function tic(maintenant) {
  if (ferme) return;
  if (!enPause) restant -= maintenant - precedent;
  precedent = maintenant;
  barre.style.transform = `scaleX(${Math.max(0, restant / DUREE_MS)})`;
  if (restant <= 0) fermer();
  else requestAnimationFrame(tic);
}
requestAnimationFrame(tic);
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") fermer();
});
