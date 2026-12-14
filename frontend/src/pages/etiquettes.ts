// Étiquettes : planches A4 ou imprimante d'étiquettes, en QR code ou Code128.

import { api, requete, urlImage } from "../api";
import { carteProduit, vide } from "../composants";
import { champ, differer, h, icone, liste, occupe, remplacer, toast, toastErreur } from "../dom";
import { devise, ecrireLocal, lireLocal, peut, suiviPrix } from "../etat";
import { montant, t } from "../i18n";
import type { Parametres } from "../main";
import type { Produit } from "../types";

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

/** Catégorie avec une pastille de sa couleur (imprimée en couleur si l'imprimante le permet). */
function categorieEtiquette(nom: string, couleur: string | null | undefined): HTMLElement {
  const pastille = h("span", { class: "pastille-categorie" });
  // Couleur posée via le CSSOM : une valeur invalide est simplement ignorée.
  if (couleur) pastille.style.backgroundColor = couleur;
  return h("div", { class: "etiquette-categorie" }, pastille, h("span", null, nom));
}

/** Construit le DOM d'une étiquette. */
function construireEtiquette(e: Etiquette, o: Options, f: Format, images: Map<string, string>): HTMLElement {
  const img = h("img", { class: `symbole ${o.symbole}`, alt: e.code, src: images.get(e.code) ?? "" });
  const paysage = o.symbole === "qr" && f.largeur >= f.hauteur * 1.3;
  return h(
    "div",
    { class: `etiquette ${paysage ? "paysage" : "portrait"} ${o.symbole}` },
    img,
    h(
      "div",
      { class: "etiquette-texte" },
      o.nom && e.nom ? h("div", { class: "etiquette-nom" }, e.nom) : null,
      o.texteCode ? h("div", { class: "etiquette-code" }, e.code) : null,
      e.categorie ? categorieEtiquette(e.categorie, e.couleur) : null,
      e.detail ? h("div", { class: "etiquette-detail" }, e.detail) : null,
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

/** Répartit les étiquettes en feuilles. */
function feuilles(liste: (Etiquette | null)[], f: Format): (Etiquette | null)[][] {
  const parFeuille = f.type === "planche" ? (f.colonnes ?? 1) * (f.lignes ?? 1) : liste.length || 1;
  const r: (Etiquette | null)[][] = [];
  for (let i = 0; i < liste.length; i += parFeuille) r.push(liste.slice(i, i + parFeuille));
  return r;
}

export function pageEtiquettes(conteneur: HTMLElement, params: Parametres): () => void {
  const o = lireOptions();
  const selection = new Map<string, Etiquette>();
  const images = new Map<string, string>();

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

  const majVisibilite = () => {
    const f = formatEffectif(o);
    zonePerso.hidden = o.format !== "perso";
    zoneDecalage.hidden = f.type !== "planche";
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

  // --------------------------------------------------------- Sélection
  const listeSelection = h("div", { class: "liste-selection" });
  const majSelection = () => {
    remplacer(
      listeSelection,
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

  // ------------------------------------------------------------ Aperçu
  const zoneApercu = h("div", { class: "apercu-etiquettes" });
  const styleApercu = h("style");

  /** Liste finale (copies + emplacements sautés). */
  const listeFinale = (): (Etiquette | null)[] => {
    const f = formatEffectif(o);
    const r: (Etiquette | null)[] = [];
    if (f.type === "planche") for (let i = 0; i < o.decalage; i++) r.push(null);
    for (const e of selection.values()) for (let i = 0; i < o.copies; i++) r.push(e);
    return r;
  };

  /** Charge les images manquantes (en parallèle, par lots). */
  const chargerImages = async (codes: string[]) => {
    const manquants = [...new Set(codes)].filter((c) => !images.has(c));
    for (let i = 0; i < manquants.length; i += 12) {
      await Promise.all(
        manquants.slice(i, i + 12).map(async (c) => {
          try {
            images.set(c, await urlImage(cheminSymbole(c, o.symbole)));
          } catch {
            images.set(c, "");
          }
        }),
      );
    }
  };

  let generationApercu = 0;
  const apercu = async () => {
    const g = ++generationApercu;
    const f = formatEffectif(o);
    const tout = listeFinale();
    if (!selection.size) {
      remplacer(zoneApercu);
      return;
    }
    const premiere = feuilles(tout, f)[0] ?? [];
    await chargerImages(premiere.filter(Boolean).map((e) => e!.code));
    if (g !== generationApercu) return;
    styleApercu.textContent = `.apercu-etiquettes .etiquette { width: ${f.largeur}mm; height: ${f.hauteur}mm; }`;
    const total = tout.filter(Boolean).length;
    remplacer(
      zoneApercu,
      h("p", { class: "discret petit" }, t("etiquettes.resume", { n: total, f: feuilles(tout, f).length })),
      h(
        "div",
        { class: `apercu-feuille ${f.type}`, style: f.type === "planche" ? `grid-template-columns: repeat(${f.colonnes}, ${f.largeur}mm)` : "" },
        (f.type === "planche" ? premiere : premiere.slice(0, 6)).map((e) =>
          e ? construireEtiquette(e, o, f, images) : h("div", { class: "etiquette sautee" }),
        ),
      ),
    );
  };

  // ---------------------------------------------------------- Impression
  const imprimer = h("button", { class: "btn btn-primaire btn-large" }, icone("imprimer"), t("etiquettes.imprimer"));
  imprimer.addEventListener("click", () =>
    void occupe(imprimer, async () => {
      if (!selection.size) throw new Error(t("etiquettes.selection_vide"));
      const f = formatEffectif(o);
      const tout = listeFinale();
      await chargerImages(tout.filter(Boolean).map((e) => e!.code));
      document.getElementById("zone-impression")?.remove();
      const style = h("style", { id: "style-impression" });
      style.textContent = styleImpression(f);
      const zone = h(
        "div",
        { id: "zone-impression" },
        style,
        feuilles(tout, f).map((feuille) =>
          h("div", { class: "feuille" }, feuille.map((e) => (e ? construireEtiquette(e, o, f, images) : h("div", { class: "etiquette sautee" })))),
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
          h("div", { class: "grille-2" }, champ(t("etiquettes.copies"), copies), zoneDecalage),
          imprimer,
          h("p", { class: "discret petit" }, t("etiquettes.aide_impression")),
        ),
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
