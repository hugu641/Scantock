// Étiquettes : planches A4 ou imprimante d'étiquettes, en QR code ou Code128.

import { api, requete, urlImage, urlServeur } from "../api";
import { carteProduit, vide } from "../composants";
import { champ, differer, h, icone, liste, occupe, remplacer, toast, toastErreur } from "../dom";
import { devise, ecrireLocal, etat, lireLocal, peut, suiviPrix } from "../etat";
import { montant, t } from "../i18n";
import type { Parametres } from "../main";
import type { InfoConnexion, Produit } from "../types";
import { lienPoste, type PosteScan } from "./reglages";

/** Format d'étiquette (dimensions en millimètres). */
interface Format {
  id: string;
  libelle: string;
  /** `planche` : feuille A4 découpée ; `rouleau` : une étiquette par page. */
  type: "planche" | "rouleau";
  largeur: number;
  hauteur: number;
  colonnes?: number;
  lignes?: number;
}

const FORMATS: Format[] = [
  { id: "a4-3x8", libelle: "A4 · 24 étiquettes 70 × 37 mm", type: "planche", largeur: 70, hauteur: 37, colonnes: 3, lignes: 8 },
  { id: "a4-3x7", libelle: "A4 · 21 étiquettes 70 × 42,3 mm", type: "planche", largeur: 70, hauteur: 42.3, colonnes: 3, lignes: 7 },
  { id: "a4-4x10", libelle: "A4 · 40 étiquettes 52,5 × 29,7 mm", type: "planche", largeur: 52.5, hauteur: 29.7, colonnes: 4, lignes: 10 },
  { id: "a4-5x13", libelle: "A4 · 65 étiquettes 38,1 × 21,2 mm", type: "planche", largeur: 38.1, hauteur: 21.2, colonnes: 5, lignes: 13 },
  { id: "a4-2x7", libelle: "A4 · 14 étiquettes 105 × 42,3 mm", type: "planche", largeur: 105, hauteur: 42.3, colonnes: 2, lignes: 7 },
  { id: "r-62x29", libelle: "Rouleau · 62 × 29 mm", type: "rouleau", largeur: 62, hauteur: 29 },
  { id: "r-50x25", libelle: "Rouleau · 50 × 25 mm", type: "rouleau", largeur: 50, hauteur: 25 },
  { id: "r-57x32", libelle: "Rouleau · 57 × 32 mm", type: "rouleau", largeur: 57, hauteur: 32 },
  { id: "r-40x30", libelle: "Rouleau · 40 × 30 mm", type: "rouleau", largeur: 40, hauteur: 30 },
  { id: "r-102x51", libelle: "Rouleau · 102 × 51 mm", type: "rouleau", largeur: 102, hauteur: 51 },
  { id: "perso", libelle: "Rouleau · format personnalisé", type: "rouleau", largeur: 60, hauteur: 30 },
];

/** Contenu d'une étiquette. */
interface Etiquette {
  code: string;
  nom: string;
  detail: string;
  /** Catégorie affichée (si l'option est cochée) et sa couleur. */
  categorie?: string;
  couleur?: string | null;
  /** Étiquette de séparation entre deux groupes (porte le nom du groupe dans `nom`). */
  separateur?: boolean;
  /**
   * URL encodée dans le QR au lieu d'un simple code (étiquette « catégorie » :
   * ouvre la liste scannable de la catégorie). Toujours un QR, jamais un code-barres.
   */
  lien?: string;
}

/** Ordre d'impression. */
type Tri = "ajout" | "nom" | "nom_desc" | "categorie" | "emplacement" | "code" | "quantite" | "quantite_desc" | "recent";
/** Regroupement des étiquettes. */
type Groupe = "aucun" | "categorie" | "emplacement";

/** Une page (planche) ou, pour un rouleau, toute la bande. */
interface PageEtiquettes {
  /** Groupe de la page quand chaque groupe commence une nouvelle page. */
  groupe: string | null;
  cases: (Etiquette | null)[];
}

interface Options {
  format: string;
  symbole: "qr" | "code128";
  nom: boolean;
  texteCode: boolean;
  prix: boolean;
  emplacement: boolean;
  categorie: boolean;
  copies: number;
  /** `fixe` : `copies` exemplaires ; `stock` : un par unité en stock (au moins 1). */
  modeCopies: "fixe" | "stock";
  tri: Tri;
  groupe: Groupe;
  /** Chaque groupe commence sur une nouvelle planche. */
  nouvellePage: boolean;
  /** Étiquette portant le nom du groupe avant chaque groupe. */
  separateur: boolean;
  decalage: number;
  largeurPerso: number;
  hauteurPerso: number;
}

function lireOptions(): Options {
  const defaut: Options = {
    format: "a4-3x8",
    symbole: "qr",
    nom: true,
    texteCode: true,
    prix: false,
    emplacement: false,
    categorie: true,
    copies: 1,
    modeCopies: "fixe",
    tri: "ajout",
    groupe: "aucun",
    nouvellePage: true,
    separateur: false,
    decalage: 0,
    largeurPerso: 60,
    hauteurPerso: 30,
  };
  try {
    return { ...defaut, ...JSON.parse(lireLocal("etiquettes:options") ?? "{}"), decalage: 0 };
  } catch {
    return defaut;
  }
}

function formatEffectif(o: Options): Format {
  const f = FORMATS.find((x) => x.id === o.format) ?? FORMATS[0];
  if (f.id === "perso") return { ...f, largeur: o.largeurPerso || 60, hauteur: o.hauteurPerso || 30 };
  return f;
}

/** Chemin de l'image du symbole pour un code. */
function cheminSymbole(code: string, symbole: Options["symbole"]): string {
  const c = encodeURIComponent(code);
  return symbole === "qr" ? `/qr/${c}.svg?taille=300` : `/code128/${c}.svg?texte=0`;
}

/** Chemin de l'image du symbole d'une étiquette (QR d'URL pour les catégories). */
function symboleEtiquette(e: Etiquette, symbole: Options["symbole"]): string {
  if (e.lien) return `/qr.svg?texte=${encodeURIComponent(e.lien)}&taille=300`;
  return cheminSymbole(e.code, symbole);
}

/** Catégorie avec une pastille de sa couleur (imprimée en couleur si l'imprimante le permet). */
function categorieEtiquette(nom: string, couleur: string | null | undefined): HTMLElement {
  const pastille = h("span", { class: "pastille-categorie" });
  // Couleur posée via le CSSOM : une valeur invalide est simplement ignorée.
  if (couleur) pastille.style.backgroundColor = couleur;
  return h("div", { class: "etiquette-categorie" }, pastille, h("span", null, nom));
}

/** Construit le DOM d'une étiquette. */
function construireEtiquette(e: Etiquette, o: Options, f: Format, images: Map<string, string>): HTMLElement {
  if (e.separateur) {
    const pastille = h("span", { class: "pastille-categorie" });
    if (e.couleur) pastille.style.backgroundColor = e.couleur;
    return h(
      "div",
      { class: "etiquette separateur" },
      h("div", { class: "separateur-type" }, e.detail),
      h("div", { class: "separateur-nom" }, e.couleur ? pastille : null, h("span", null, e.nom)),
    );
  }
  // Une étiquette « catégorie » encode une URL (liste scannable) : toujours un QR,
  // le nom de la catégorie à la place du code, jamais de code-barres.
  const estLien = !!e.lien;
  const sym = estLien ? "qr" : o.symbole;
  const img = h("img", { class: `symbole ${sym}`, alt: e.nom || e.code, src: images.get(e.code) ?? "" });
  const paysage = sym === "qr" && f.largeur >= f.hauteur * 1.3;
  const pastille = () => {
    const p = h("span", { class: "pastille-categorie" });
    if (e.couleur) p.style.backgroundColor = e.couleur;
    return p;
  };
  return h(
    "div",
    { class: `etiquette ${paysage ? "paysage" : "portrait"} ${sym}${estLien ? " etiquette-categorie-qr" : ""}` },
    img,
    h(
      "div",
      { class: "etiquette-texte" },
      (o.nom || estLien) && e.nom ? h("div", { class: "etiquette-nom" }, estLien && e.couleur ? pastille() : null, h("span", null, e.nom)) : null,
      !estLien && o.texteCode ? h("div", { class: "etiquette-code" }, e.code) : null,
      !estLien && e.categorie ? categorieEtiquette(e.categorie, e.couleur) : null,
      estLien ? h("div", { class: "etiquette-detail" }, t("etiquettes.categorie_qr_detail")) : e.detail ? h("div", { class: "etiquette-detail" }, e.detail) : null,
    ),
  );
}

/** Feuille de style d'impression adaptée au format (dimensions en mm, valeurs numériques). */
function styleImpression(f: Format): string {
  const mm = (v: number) => `${Math.max(0, Math.round(v * 100) / 100)}mm`;
  if (f.type === "planche") {
    const col = f.colonnes ?? 1;
    const lig = f.lignes ?? 1;
    const margeH = (297 - lig * f.hauteur) / 2;
    const margeL = (210 - col * f.largeur) / 2;
    return `@page { size: A4 portrait; margin: 0; }
      #zone-impression .feuille { width: 210mm; height: 297mm; padding: ${mm(margeH)} ${mm(margeL)};
        display: grid; grid-template-columns: repeat(${col}, ${mm(f.largeur)}); grid-auto-rows: ${mm(f.hauteur)};
        box-sizing: border-box; page-break-after: always; break-after: page; }
      #zone-impression .etiquette { width: ${mm(f.largeur)}; height: ${mm(f.hauteur)}; }`;
  }
  return `@page { size: ${mm(f.largeur)} ${mm(f.hauteur)}; margin: 0; }
    #zone-impression .feuille { display: block; }
    #zone-impression .etiquette { width: ${mm(f.largeur)}; height: ${mm(f.hauteur)}; page-break-after: always; break-after: page; }`;
}


export function pageEtiquettes(conteneur: HTMLElement, params: Parametres): () => void {
  const o = lireOptions();
  const selection = new Map<string, Etiquette>();
  const images = new Map<string, string>();

  // Base réelle du serveur pour les QR « catégorie » : il faut une adresse
  // joignable par un autre appareil (IP du réseau local), pas l'origine interne
  // de l'application (« tauri.localhost ») ni « 127.0.0.1 ». Le serveur la connaît.
  let baseLien = urlServeur();
  void api<InfoConnexion>("GET", "/connexion-info")
    .then((info) => {
      const adresse = info.adresses.find((a) => a.url.startsWith("http"));
      if (adresse) baseLien = adresse.url.replace(/\/+$/, "");
    })
    .catch(() => undefined);

  const sauver = () => ecrireLocal("etiquettes:options", JSON.stringify({ ...o, decalage: 0 }));

  const etiquetteDe = (p: Produit): Etiquette => {
    const details: string[] = [];
    if (o.prix && suiviPrix() && p.prix_achat !== null) details.push(montant(p.prix_achat, devise()));
    if (o.emplacement && p.emplacement_nom) details.push(p.emplacement_nom);
    return {
      code: p.code,
      nom: p.nom,
      detail: details.join(" · "),
      categorie: o.categorie && p.categorie_nom ? p.categorie_nom : undefined,
      couleur: p.categorie_couleur,
    };
  };
  const produitsSelectionnes = new Map<string, Produit>();

  // ------------------------------------------------------------ Options
  const format = liste(FORMATS.map((f) => ({ valeur: f.id, libelle: f.libelle })), o.format);
  const largeur = h("input", { type: "number", min: "15", max: "200", step: "0.5", props: { value: String(o.largeurPerso) } });
  const hauteur = h("input", { type: "number", min: "10", max: "300", step: "0.5", props: { value: String(o.hauteurPerso) } });
  const zonePerso = h("div", { class: "grille-2" }, champ(t("etiquettes.largeur"), largeur), champ(t("etiquettes.hauteur"), hauteur));
  const symbole = liste(
    [
      { valeur: "qr", libelle: t("etiquettes.qr") },
      { valeur: "code128", libelle: t("etiquettes.code128") },
    ],
    o.symbole,
  );
  const caseOpt = (cle: "nom" | "texteCode" | "prix" | "emplacement" | "categorie", libelle: string) => {
    const c = h("input", { type: "checkbox", props: { checked: o[cle] } });
    c.addEventListener("change", () => {
      o[cle] = c.checked;
      for (const [k, p] of produitsSelectionnes) selection.set(k, etiquetteDe(p));
      sauver();
      void apercu();
    });
    return h("label", { class: "case" }, c, libelle);
  };
  const copies = h("input", { type: "number", min: "1", max: "500", props: { value: String(o.copies) } });
  const decalage = h("input", { type: "number", min: "0", max: "200", props: { value: "0" } });
  const zoneDecalage = champ(t("etiquettes.decalage"), decalage, t("etiquettes.decalage_aide"));

  let zones: { plage: HTMLElement; copies: HTMLElement; nouvellePage: HTMLElement; separateur: HTMLElement } | null = null;
  const majVisibilite = () => {
    const f = formatEffectif(o);
    zonePerso.hidden = o.format !== "perso";
    zoneDecalage.hidden = f.type !== "planche";
    // Réglages d'organisation (créés plus bas, d'où le test).
    if (zones) {
      zones.plage.hidden = f.type !== "planche";
      zones.copies.hidden = o.modeCopies !== "fixe";
      zones.nouvellePage.hidden = o.groupe === "aucun" || f.type !== "planche";
      zones.separateur.hidden = o.groupe === "aucun";
    }
  };
  format.addEventListener("change", () => {
    o.format = format.value;
    majVisibilite();
    sauver();
    void apercu();
  });
  for (const [el, cle] of [
    [largeur, "largeurPerso"],
    [hauteur, "hauteurPerso"],
    [copies, "copies"],
    [decalage, "decalage"],
  ] as [HTMLInputElement, "largeurPerso" | "hauteurPerso" | "copies" | "decalage"][]) {
    el.addEventListener(
      "input",
      differer(() => {
        const v = parseFloat(el.value.replace(",", "."));
        if (Number.isFinite(v) && v >= 0) o[cle] = cle === "copies" ? Math.max(1, Math.min(500, Math.round(v))) : v;
        sauver();
        void apercu();
      }, 300),
    );
  }
  symbole.addEventListener("change", () => {
    o.symbole = symbole.value as Options["symbole"];
    images.clear();
    sauver();
    void apercu();
  });

  // ------------------------------------------------------ Organisation
  /** Plage de pages à imprimer (0 = toutes) ; non mémorisée, comme le décalage. */
  const plage = { de: 0, a: 0 };
  const choix = <K extends "tri" | "groupe" | "modeCopies">(cle: K, options: { valeur: Options[K]; libelle: string }[]) => {
    const sel = liste(options as { valeur: string; libelle: string }[], o[cle]);
    sel.addEventListener("change", () => {
      o[cle] = sel.value as Options[K];
      majVisibilite();
      sauver();
      void apercu();
    });
    return sel;
  };
  const choixTri = choix("tri", [
    { valeur: "ajout", libelle: t("etiquettes.tri_ajout") },
    { valeur: "nom", libelle: t("etiquettes.tri_nom") },
    { valeur: "nom_desc", libelle: t("etiquettes.tri_nom_desc") },
    { valeur: "categorie", libelle: t("etiquettes.tri_categorie") },
    { valeur: "emplacement", libelle: t("etiquettes.tri_emplacement") },
    { valeur: "code", libelle: t("etiquettes.tri_code") },
    { valeur: "quantite", libelle: t("etiquettes.tri_quantite") },
    { valeur: "quantite_desc", libelle: t("etiquettes.tri_quantite_desc") },
    { valeur: "recent", libelle: t("etiquettes.tri_recent") },
  ]);
  const choixGroupe = choix("groupe", [
    { valeur: "aucun", libelle: t("etiquettes.groupe_aucun") },
    { valeur: "categorie", libelle: t("etiquettes.groupe_categorie") },
    { valeur: "emplacement", libelle: t("etiquettes.groupe_emplacement") },
  ]);
  const choixCopies = choix("modeCopies", [
    { valeur: "fixe", libelle: t("etiquettes.copies_fixe") },
    { valeur: "stock", libelle: t("etiquettes.copies_stock") },
  ]);
  const caseBool = (cle: "nouvellePage" | "separateur", libelle: string, aide: string) => {
    const c = h("input", { type: "checkbox", props: { checked: o[cle] } });
    c.addEventListener("change", () => {
      o[cle] = c.checked;
      sauver();
      void apercu();
    });
    return h("label", { class: "case" }, c, h("span", null, libelle, h("br"), h("small", { class: "discret" }, aide)));
  };
  const caseNouvellePage = caseBool("nouvellePage", t("etiquettes.nouvelle_page"), t("etiquettes.nouvelle_page_aide"));
  const caseSeparateur = caseBool("separateur", t("etiquettes.separateur"), t("etiquettes.separateur_aide"));
  const pageDe = h("input", { type: "number", min: "1", placeholder: "1", "aria-label": t("etiquettes.page_de") });
  const pageA = h("input", { type: "number", min: "1", placeholder: t("etiquettes.derniere"), "aria-label": t("etiquettes.page_a") });
  for (const [el, cle] of [[pageDe, "de"], [pageA, "a"]] as [HTMLInputElement, "de" | "a"][]) {
    el.addEventListener(
      "input",
      differer(() => {
        const v = parseInt(el.value, 10);
        plage[cle] = Number.isFinite(v) && v > 0 ? v : 0;
        void apercu();
      }, 300),
    );
  }
  const zonePlage = champ(t("etiquettes.pages"), h("div", { class: "ligne plage-pages" }, pageDe, h("span", null, t("etiquettes.a")), pageA), t("etiquettes.pages_aide"));
  const zoneCopies = champ(t("etiquettes.copies"), copies);
  zones = { plage: zonePlage, copies: zoneCopies, nouvellePage: caseNouvellePage, separateur: caseSeparateur };

  // --------------------------------------------------------- Sélection
  const listeSelection = h("div", { class: "liste-selection" });
  const majSelection = () => {
    remplacer(
      listeSelection,
      selection.size ? h("p", { class: "discret petit" }, t("etiquettes.n_selectionnes", { n: selection.size })) : null,
      selection.size
        ? [...selection.entries()].map(([cle, e]) =>
            h(
              "div",
              { class: "ligne-selection" },
              h("span", null, h("strong", null, e.nom || t("etiquettes.sans_nom")), " ", h("span", { class: "discret code" }, e.code)),
              h(
                "button",
                {
                  class: "btn-icone",
                  "aria-label": t("commun.retirer"),
                  on: {
                    click: () => {
                      selection.delete(cle);
                      produitsSelectionnes.delete(cle);
                      majSelection();
                      void apercu();
                    },
                  },
                },
                icone("fermer"),
              ),
            ),
          )
        : vide(t("etiquettes.selection_vide")),
    );
  };
  const ajouterProduit = (p: Produit) => {
    const cle = `p${p.id}`;
    produitsSelectionnes.set(cle, p);
    selection.set(cle, etiquetteDe(p));
    majSelection();
    void apercu();
  };

  // Étiquettes « catégorie » : un QR qui, scanné, ouvre la liste des articles de la
  // catégorie où chacun s'ajoute ou se retire. Comme dans Réglages › Postes de scan, le
  // QR passe par un poste : n'importe quel téléphone s'en sert sans compte ni code PIN.
  // Sans poste (ou pour un non-administrateur), il ouvre la page Stock (connexion requise).
  type Cat = (typeof etat.categories)[number];
  let postes: PosteScan[] = [];
  let posteChoisi: PosteScan | null = null;
  const etiquetteCategorie = (c: Cat): Etiquette => ({
    code: `cat:${c.id}`,
    nom: c.nom,
    detail: "",
    couleur: c.couleur,
    lien: posteChoisi ? `${lienPoste(posteChoisi)}/categorie/${c.id}` : `${baseLien}/#/stock?categorie_id=${c.id}`,
  });
  /** Recalcule les QR « catégorie » déjà ajoutés (après un changement de poste). */
  const majQrCategories = () => {
    let change = false;
    for (const c of etat.categories) {
      if (selection.has(`cat:${c.id}`)) {
        selection.set(`cat:${c.id}`, etiquetteCategorie(c));
        change = true;
      }
    }
    if (change) void apercu();
  };
  const ajouterCategorie = (c: Cat) => {
    selection.set(`cat:${c.id}`, etiquetteCategorie(c));
    majSelection();
    void apercu();
  };

  const recherche = h("input", { type: "search", placeholder: t("etiquettes.ajouter_produit"), "data-scan": "1" });
  const suggestions = h("div", { class: "liste-produits compacte" });
  recherche.addEventListener(
    "input",
    differer(async () => {
      const q = recherche.value.trim();
      if (!q) return remplacer(suggestions);
      try {
        const r = await api<Produit[]>("GET", `/produits${requete({ q })}`);
        remplacer(
          suggestions,
          r.slice(0, 8).map((p) => {
            const c = carteProduit(p);
            c.addEventListener("click", (e) => {
              e.preventDefault();
              ajouterProduit(p);
              recherche.value = "";
              remplacer(suggestions);
            });
            return c;
          }),
        );
      } catch (e) {
        toastErreur(e);
      }
    }),
  );
  const tousLesProduits = h("button", { class: "btn btn-petit" }, t("etiquettes.tous_produits"));
  tousLesProduits.addEventListener("click", () =>
    void occupe(tousLesProduits, async () => {
      (await api<Produit[]>("GET", "/produits")).forEach((p) => {
        produitsSelectionnes.set(`p${p.id}`, p);
        selection.set(`p${p.id}`, etiquetteDe(p));
      });
      majSelection();
      await apercu();
    }),
  );
  const nbVierges = h("input", { type: "number", min: "1", max: "500", props: { value: "24" }, "aria-label": t("etiquettes.nb_vierges") });
  const genererVierges = h("button", { class: "btn btn-petit" }, t("etiquettes.generer_vierges"));
  genererVierges.addEventListener("click", () =>
    void occupe(genererVierges, async () => {
      const n = Math.max(1, Math.min(500, parseInt(nbVierges.value, 10) || 1));
      for (let i = 0; i < n; i++) {
        const r = await api<{ code: string }>("POST", "/codes/interne");
        selection.set(`c${r.code}`, { code: r.code, nom: "", detail: "" });
      }
      toast(t("etiquettes.vierges_ok", { n }), "succes");
      majSelection();
      await apercu();
    }),
  );
  const vider = h("button", { class: "btn btn-petit", on: { click: () => { selection.clear(); produitsSelectionnes.clear(); majSelection(); void apercu(); } } }, t("etiquettes.vider"));

  // ------------------------------------------- Ajout groupé par filtres
  let catalogue: Produit[] | null = null;
  const chargerCatalogue = async (frais = false) => {
    if (!catalogue || frais) catalogue = await api<Produit[]>("GET", "/produits");
    return catalogue;
  };
  const filtreCategorie = liste(
    [
      { valeur: "", libelle: t("stock.toutes_categories") },
      { valeur: "0", libelle: t("etiquettes.sans_categorie") },
      ...etat.categories.map((c) => ({ valeur: String(c.id), libelle: c.nom })),
    ],
    "",
    { "aria-label": t("produit.categorie") },
  );
  const filtreEmplacement = liste(
    [
      { valeur: "", libelle: t("stock.tous_emplacements") },
      { valeur: "0", libelle: t("etiquettes.sans_emplacement") },
      ...etat.emplacements.map((e) => ({ valeur: String(e.id), libelle: e.nom })),
    ],
    "",
    { "aria-label": t("produit.emplacement") },
  );
  const filtreEtat = liste(
    [
      { valeur: "", libelle: t("etiquettes.etat_tous") },
      { valeur: "en_stock", libelle: t("etiquettes.etat_en_stock") },
      { valeur: "stock_bas", libelle: t("etiquettes.etat_stock_bas") },
      { valeur: "rupture", libelle: t("etiquettes.etat_rupture") },
    ],
    "",
    { "aria-label": t("etiquettes.etat") },
  );
  const filtreCode = liste(
    [
      { valeur: "", libelle: t("etiquettes.code_tous") },
      { valeur: "interne", libelle: t("etiquettes.code_interne") },
      { valeur: "fabricant", libelle: t("etiquettes.code_fabricant") },
    ],
    "",
    { "aria-label": t("etiquettes.code") },
  );
  const filtreDate = liste(
    [
      { valeur: "", libelle: t("etiquettes.date_toujours") },
      { valeur: "1", libelle: t("etiquettes.date_jour") },
      { valeur: "7", libelle: t("etiquettes.date_semaine") },
      { valeur: "30", libelle: t("etiquettes.date_mois") },
    ],
    "",
    { "aria-label": t("etiquettes.date") },
  );
  const filtres = [filtreCategorie, filtreEmplacement, filtreEtat, filtreCode, filtreDate];
  const correspond = (p: Produit): boolean => {
    const id = (v: string, x: number | null) => v === "" || (v === "0" ? x === null : x === Number(v));
    if (!id(filtreCategorie.value, p.categorie_id) || !id(filtreEmplacement.value, p.emplacement_id)) return false;
    const e = filtreEtat.value;
    if (e === "en_stock" && p.quantite <= 0) return false;
    if (e === "stock_bas" && !p.stock_bas) return false;
    if (e === "rupture" && p.quantite > 0) return false;
    const interne = p.code.toUpperCase().startsWith("STK-");
    if ((filtreCode.value === "interne" && !interne) || (filtreCode.value === "fabricant" && interne)) return false;
    if (filtreDate.value) {
      const limite = Date.now() - Number(filtreDate.value) * 86_400_000;
      if (Date.parse(p.modifie_le) < limite) return false;
    }
    return true;
  };
  const ajouterFiltre = h("button", { class: "btn btn-primaire btn-petit", type: "button" }, icone("plus"), t("etiquettes.ajouter_filtre"));
  const compterFiltre = async () => {
    try {
      const n = (await chargerCatalogue()).filter(correspond).length;
      remplacer(ajouterFiltre, icone("plus"), t("etiquettes.ajouter_n", { n }));
      ajouterFiltre.disabled = n === 0;
    } catch {
      /* hors ligne : le bouton recharge la liste */
    }
  };
  filtres.forEach((f) => f.addEventListener("change", () => void compterFiltre()));
  ajouterFiltre.addEventListener("click", () =>
    void occupe(ajouterFiltre, async () => {
      const r = (await chargerCatalogue(true)).filter(correspond);
      for (const p of r) {
        produitsSelectionnes.set(`p${p.id}`, p);
        selection.set(`p${p.id}`, etiquetteDe(p));
      }
      toast(t("etiquettes.ajoutes", { n: r.length }), "succes");
      majSelection();
      await apercu();
      await compterFiltre();
    }),
  );
  const panneauFiltres = h(
    "details",
    { class: "ajout-filtre" },
    h("summary", null, t("etiquettes.ajout_filtre_titre")),
    h("div", { class: "grille-filtres" }, filtres),
    h("div", { class: "actions gauche" }, ajouterFiltre),
  );
  panneauFiltres.addEventListener("toggle", () => {
    if (panneauFiltres.open) void compterFiltre();
  });

  // ---------------------------------------------------- QR par catégorie
  // Choix du poste de scan utilisé par les QR (administrateurs).
  const zonePoste = h("div", { class: "choix-poste-qr" });
  const afficherPostes = () => {
    if (!peut("admin")) {
      remplacer(zonePoste, h("p", { class: "discret petit" }, t("etiquettes.qr_sans_poste_compte")));
      return;
    }
    if (!postes.length) {
      const creerPoste = h("button", { class: "btn btn-petit btn-primaire", type: "button" }, icone("plus"), t("etiquettes.qr_creer_poste"));
      creerPoste.addEventListener("click", () =>
        void occupe(creerPoste, async () => {
          await api("POST", "/postes-scan", { nom: t("etiquettes.qr_nom_poste"), utilisateur_id: null });
          await chargerPostes();
          toast(t("etiquettes.qr_poste_cree"), "succes");
        }),
      );
      remplacer(zonePoste, h("p", { class: "discret petit" }, t("etiquettes.qr_aucun_poste")), creerPoste);
      return;
    }
    const choix = liste(
      [
        ...postes.map((p) => ({ valeur: String(p.id), libelle: t("etiquettes.qr_poste_option", { nom: p.nom, compte: p.utilisateur }) })),
        { valeur: "", libelle: t("etiquettes.qr_sans_poste") },
      ],
      posteChoisi ? String(posteChoisi.id) : "",
      { "aria-label": t("etiquettes.qr_poste") },
    );
    choix.addEventListener("change", () => {
      posteChoisi = postes.find((p) => String(p.id) === choix.value) ?? null;
      ecrireLocal("etiquettes:poste", choix.value);
      majQrCategories();
      aide.textContent = t(posteChoisi ? "etiquettes.qr_poste_aide" : "etiquettes.qr_sans_poste_aide");
    });
    const aide = h("small", { class: "aide" }, t(posteChoisi ? "etiquettes.qr_poste_aide" : "etiquettes.qr_sans_poste_aide"));
    remplacer(zonePoste, champ(t("etiquettes.qr_poste"), choix), aide);
  };
  const chargerPostes = async () => {
    if (!peut("admin")) return afficherPostes();
    postes = await api<PosteScan[]>("GET", "/postes-scan").catch(() => []);
    const memo = lireLocal("etiquettes:poste");
    posteChoisi = memo === "" ? null : (postes.find((p) => String(p.id) === memo) ?? postes[0] ?? null);
    afficherPostes();
    majQrCategories();
  };
  void chargerPostes();

  const panneauCategories = h(
    "details",
    { class: "ajout-filtre ajout-categories" },
    h("summary", null, t("etiquettes.qr_categories")),
    h("p", { class: "discret petit" }, t("etiquettes.qr_categories_aide")),
    zonePoste,
    etat.categories.length
      ? h(
          "div",
          { class: "ligne wrap" },
          ...etat.categories.map((c) => {
            const b = h("button", { class: "btn btn-petit", type: "button", on: { click: () => ajouterCategorie(c) } });
            if (c.couleur) {
              const pa = h("span", { class: "pastille-categorie" });
              pa.style.backgroundColor = c.couleur;
              b.append(pa);
            }
            b.append(c.nom);
            return b;
          }),
          h(
            "button",
            { class: "btn btn-petit btn-primaire", type: "button", on: { click: () => etat.categories.forEach((c) => ajouterCategorie(c)) } },
            icone("plus"),
            t("etiquettes.toutes_categories_qr"),
          ),
        )
      : h("p", { class: "discret petit" }, t("etiquettes.aucune_categorie")),
  );

  // ------------------------------------------------------------ Aperçu
  const zoneApercu = h("div", { class: "apercu-etiquettes" });
  const styleApercu = h("style");

  const comparateur = new Intl.Collator("fr", { numeric: true, sensitivity: "base" });
  const texte = (a: string | null | undefined, b: string | null | undefined) =>
    a && b ? comparateur.compare(a, b) : a ? -1 : b ? 1 : 0; // valeurs vides en dernier

  /** Ordre d'impression des articles sélectionnés. */
  const articlesTries = (): { e: Etiquette; p: Produit | undefined; rang: number }[] => {
    const items = [...selection.entries()].map(([cle, e], rang) => ({ e, p: produitsSelectionnes.get(cle), rang }));
    const nom = (x: (typeof items)[number]) => x.p?.nom ?? x.e.nom;
    const cmp: Record<Tri, (a: (typeof items)[number], b: (typeof items)[number]) => number> = {
      ajout: (a, b) => a.rang - b.rang,
      nom: (a, b) => texte(nom(a), nom(b)),
      nom_desc: (a, b) => texte(nom(b), nom(a)),
      categorie: (a, b) => texte(a.p?.categorie_nom, b.p?.categorie_nom) || texte(nom(a), nom(b)),
      emplacement: (a, b) => texte(a.p?.emplacement_nom, b.p?.emplacement_nom) || texte(nom(a), nom(b)),
      code: (a, b) => texte(a.e.code, b.e.code),
      quantite: (a, b) => (a.p?.quantite ?? 0) - (b.p?.quantite ?? 0) || texte(nom(a), nom(b)),
      quantite_desc: (a, b) => (b.p?.quantite ?? 0) - (a.p?.quantite ?? 0) || texte(nom(a), nom(b)),
      recent: (a, b) => (b.p?.modifie_le ?? "").localeCompare(a.p?.modifie_le ?? "") || a.rang - b.rang,
    };
    return items.sort(cmp[o.tri] ?? cmp.ajout);
  };

  /** Nombre d'exemplaires d'un article. */
  const exemplaires = (p: Produit | undefined): number =>
    o.modeCopies === "stock" && p ? Math.max(1, Math.min(500, Math.ceil(p.quantite))) : o.copies;

  /** Groupes d'étiquettes (un seul sans regroupement), dans l'ordre d'impression. */
  const groupes = (): { nom: string | null; couleur: string | null; etiquettes: Etiquette[] }[] => {
    const tries = articlesTries();
    const cle = (p: Produit | undefined): { nom: string; couleur: string | null; rang: number } => {
      if (!p) return { nom: t("etiquettes.groupe_vierges"), couleur: null, rang: 2 };
      const nom = o.groupe === "categorie" ? p.categorie_nom : p.emplacement_nom;
      if (!nom) return { nom: t(o.groupe === "categorie" ? "etiquettes.sans_categorie" : "etiquettes.sans_emplacement"), couleur: null, rang: 1 };
      return { nom, couleur: o.groupe === "categorie" ? p.categorie_couleur : null, rang: 0 };
    };
    const map = new Map<string, { nom: string | null; couleur: string | null; rang: number; etiquettes: Etiquette[] }>();
    for (const { e, p } of tries) {
      const g = o.groupe === "aucun" ? { nom: null, couleur: null, rang: 0 } : cle(p);
      const k = `${g.rang}|${g.nom ?? ""}`;
      if (!map.has(k)) map.set(k, { ...g, etiquettes: [] });
      const n = exemplaires(p);
      for (let i = 0; i < n; i++) map.get(k)!.etiquettes.push(e);
    }
    return [...map.values()].sort((a, b) => a.rang - b.rang || texte(a.nom, b.nom));
  };

  /** Pages à imprimer : copies, regroupement, séparateurs, nouvelles pages et étiquettes sautées. */
  const pages = (): PageEtiquettes[] => {
    const f = formatEffectif(o);
    const gs = groupes();
    const typeGroupe = t(o.groupe === "categorie" ? "produit.categorie" : "produit.emplacement");
    const avecSeparateur = (g: (typeof gs)[number]): Etiquette[] =>
      o.separateur && o.groupe !== "aucun"
        ? [{ code: "", nom: g.nom ?? "", detail: typeGroupe, couleur: g.couleur, separateur: true }, ...g.etiquettes]
        : g.etiquettes;
    const sautees: null[] = f.type === "planche" ? Array.from({ length: o.decalage }, () => null) : [];
    if (f.type === "rouleau") return [{ groupe: null, cases: gs.flatMap(avecSeparateur) }];
    const parFeuille = (f.colonnes ?? 1) * (f.lignes ?? 1);
    const decouper = (cases: (Etiquette | null)[], groupe: string | null): PageEtiquettes[] => {
      const r: PageEtiquettes[] = [];
      for (let i = 0; i < cases.length; i += parFeuille) r.push({ groupe, cases: cases.slice(i, i + parFeuille) });
      return r;
    };
    if (o.groupe !== "aucun" && o.nouvellePage) {
      return gs.flatMap((g, i) => decouper([...(i === 0 ? sautees : []), ...avecSeparateur(g)], g.nom));
    }
    return decouper([...sautees, ...gs.flatMap(avecSeparateur)], null);
  };

  /** Pages retenues pour l'impression (plage « de … à … »). */
  const pagesAImprimer = (toutes: PageEtiquettes[]): PageEtiquettes[] => {
    const de = Math.max(1, plage.de || 1);
    const a = Math.min(toutes.length, plage.a || toutes.length);
    return toutes.slice(de - 1, Math.max(de - 1, a));
  };

  /** Charge les images manquantes (en parallèle, par lots). */
  const chargerImages = async (etiquettes: Etiquette[]) => {
    const manquants = new Map<string, Etiquette>();
    for (const e of etiquettes) if (!images.has(e.code) && !manquants.has(e.code)) manquants.set(e.code, e);
    const liste = [...manquants.values()];
    for (let i = 0; i < liste.length; i += 12) {
      await Promise.all(
        liste.slice(i, i + 12).map(async (e) => {
          try {
            images.set(e.code, await urlImage(symboleEtiquette(e, o.symbole)));
          } catch {
            images.set(e.code, "");
          }
        }),
      );
    }
  };

  let generationApercu = 0;
  let pageApercu = 0;
  const apercu = async () => {
    const g = ++generationApercu;
    const f = formatEffectif(o);
    if (!selection.size) {
      remplacer(zoneApercu);
      return;
    }
    const toutes = pages();
    pageApercu = Math.min(Math.max(0, pageApercu), toutes.length - 1);
    const page = toutes[pageApercu] ?? { groupe: null, cases: [] };
    const visibles = f.type === "planche" ? page.cases : page.cases.slice(0, 12);
    await chargerImages(visibles.filter((e): e is Etiquette => !!e && !e.separateur));
    if (g !== generationApercu) return;
    styleApercu.textContent = `.apercu-etiquettes .etiquette { width: ${f.largeur}mm; height: ${f.hauteur}mm; }`;
    const total = toutes.reduce((n, p) => n + p.cases.filter((e) => e && !e.separateur).length, 0);
    const retenues = pagesAImprimer(toutes);
    const dansPlage = retenues.includes(page);
    const nbGroupes = o.groupe === "aucun" ? 0 : groupes().length;
    const aller = (d: number) => {
      pageApercu += d;
      void apercu();
    };
    remplacer(
      zoneApercu,
      h(
        "p",
        { class: "discret petit" },
        t("etiquettes.resume", { n: total, f: toutes.length }),
        nbGroupes ? ` · ${t("etiquettes.resume_groupes", { n: nbGroupes })}` : null,
        retenues.length !== toutes.length ? ` · ${t("etiquettes.resume_plage", { n: retenues.length })}` : null,
      ),
      f.type === "planche" && toutes.length > 1
        ? h(
            "div",
            { class: "navigation-pages" },
            h("button", { class: "btn btn-petit", type: "button", disabled: pageApercu === 0, "aria-label": t("etiquettes.page_precedente"), on: { click: () => aller(-1) } }, "‹"),
            h("strong", null, t("etiquettes.page_n", { n: pageApercu + 1, total: toutes.length })),
            h("button", { class: "btn btn-petit", type: "button", disabled: pageApercu >= toutes.length - 1, "aria-label": t("etiquettes.page_suivante"), on: { click: () => aller(1) } }, "›"),
            page.groupe ? h("span", { class: "badge-groupe" }, page.groupe) : null,
            dansPlage ? null : h("span", { class: "discret petit" }, t("etiquettes.hors_plage")),
          )
        : null,
      h(
        "div",
        { class: `apercu-feuille ${f.type}${dansPlage ? "" : " hors-plage"}`, style: f.type === "planche" ? `grid-template-columns: repeat(${f.colonnes}, ${f.largeur}mm)` : "" },
        visibles.map((e) => (e ? construireEtiquette(e, o, f, images) : h("div", { class: "etiquette sautee" }))),
      ),
    );
  };

  // ---------------------------------------------------------- Impression
  const imprimer = h("button", { class: "btn btn-primaire btn-large" }, icone("imprimer"), t("etiquettes.imprimer"));
  imprimer.addEventListener("click", () =>
    void occupe(imprimer, async () => {
      if (!selection.size) throw new Error(t("etiquettes.selection_vide"));
      const f = formatEffectif(o);
      const retenues = pagesAImprimer(pages());
      if (!retenues.length) throw new Error(t("etiquettes.plage_vide"));
      await chargerImages(retenues.flatMap((p) => p.cases).filter((e): e is Etiquette => !!e && !e.separateur));
      document.getElementById("zone-impression")?.remove();
      const style = h("style", { id: "style-impression" });
      style.textContent = styleImpression(f);
      const zone = h(
        "div",
        { id: "zone-impression" },
        style,
        retenues.map((page) =>
          h("div", { class: "feuille" }, page.cases.map((e) => (e ? construireEtiquette(e, o, f, images) : h("div", { class: "etiquette sautee" })))),
        ),
      );
      document.body.appendChild(zone);
      // Attendre le chargement de toutes les images avant d'imprimer.
      await Promise.all(
        Array.from(zone.querySelectorAll("img")).map((img) =>
          img.complete ? Promise.resolve() : new Promise((r) => { img.onload = r; img.onerror = r; }),
        ),
      );
      document.body.classList.add("impression");
      const nettoyer = () => {
        document.body.classList.remove("impression");
        zone.remove();
        window.removeEventListener("afterprint", nettoyer);
      };
      window.addEventListener("afterprint", nettoyer);
      window.print();
      // Certains navigateurs n'émettent pas `afterprint` : nettoyage de secours.
      setTimeout(nettoyer, 60000);
    }),
  );

  majVisibilite();
  majSelection();
  conteneur.appendChild(
    h(
      "div",
      { class: "page" },
      styleApercu,
      h("div", { class: "entete-page" }, h("h1", null, t("nav.etiquettes"))),
      h(
        "div",
        { class: "colonnes" },
        h(
          "section",
          { class: "carte" },
          h("h2", null, t("etiquettes.contenu")),
          recherche,
          suggestions,
          h("div", { class: "ligne wrap" }, tousLesProduits, vider),
          panneauFiltres,
          panneauCategories,
          peut("utilisateur")
            ? h("div", { class: "ligne wrap" }, nbVierges, genererVierges, h("small", { class: "aide" }, t("etiquettes.vierges_aide")))
            : null,
          listeSelection,
        ),
        h(
          "section",
          { class: "carte" },
          h("h2", null, t("etiquettes.mise_en_page")),
          champ(t("etiquettes.format"), format),
          zonePerso,
          champ(t("etiquettes.symbole"), symbole),
          h("div", { class: "options-cases" }, caseOpt("nom", t("etiquettes.opt_nom")), caseOpt("texteCode", t("etiquettes.opt_code")), suiviPrix() ? caseOpt("prix", t("etiquettes.opt_prix")) : null, caseOpt("categorie", t("etiquettes.opt_categorie")), caseOpt("emplacement", t("etiquettes.opt_emplacement"))),
          h("div", { class: "grille-2" }, champ(t("etiquettes.mode_copies"), choixCopies), zoneCopies),
          zoneDecalage,
          imprimer,
          h("p", { class: "discret petit" }, t("etiquettes.aide_impression")),
        ),
      ),
      h(
        "section",
        { class: "carte" },
        h("h2", null, t("etiquettes.organisation")),
        h(
          "div",
          { class: "grille-organisation" },
          champ(t("etiquettes.tri"), choixTri),
          champ(t("etiquettes.regrouper"), choixGroupe, t("etiquettes.regrouper_aide")),
          zonePlage,
        ),
        h("div", { class: "options-cases" }, caseNouvellePage, caseSeparateur),
      ),
      h("section", { class: "carte" }, h("h2", null, t("etiquettes.apercu")), zoneApercu),
    ),
  );

  // Produits passés dans l'URL (`etiquettes?ids=1,2,3`).
  const ids = (params.requete.get("ids") ?? "").split(",").map(Number).filter((n) => n > 0);
  if (ids.length) {
    void Promise.all(ids.map((id) => api<Produit>("GET", `/produits/${id}`).catch(() => null))).then((ps) => {
      ps.forEach((p) => p && ajouterProduit(p));
    });
  }
  return () => {
    generationApercu++;
  };
}
