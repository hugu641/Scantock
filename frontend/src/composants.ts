// Composants d'interface réutilisés par plusieurs pages.

import { api, apiFichier, chargerImage, ErreurApi } from "./api";
import { champ, confirmer, fenetre, h, icone, liste, occupe, remplacer, toast, type Enfant } from "./dom";
import { chargerReferentiels, devise, etat, peut, suiviPrix, unites } from "./etat";
import { dateRelative, montant, nombre, t } from "./i18n";
import { allerA } from "./navigation";
import { bip, cameraDisponible, scannerCamera } from "./scanner";
import type { Champ, DonneesProduit, Mouvement, Produit, TypeMouvement } from "./types";

/** Libellé et icône d'un type de mouvement. */
export function infoMouvement(type: TypeMouvement): { libelle: string; icone: string; signe: string } {
  switch (type) {
    case "entree":
      return { libelle: t("mouvement.entree"), icone: "plus", signe: "+" };
    case "sortie":
      return { libelle: t("mouvement.sortie"), icone: "moins", signe: "−" };
    case "inventaire":
      return { libelle: t("mouvement.inventaire"), icone: "inventaire", signe: "=" };
    default:
      return { libelle: t("mouvement.transfert"), icone: "transfert", signe: "→" };
  }
}

/** Pastille de catégorie colorée. */
export function pastilleCategorie(p: { categorie_nom: string | null; categorie_couleur: string | null }): HTMLElement | null {
  if (!p.categorie_nom) return null;
  const couleur = /^#[0-9a-f]{6}$/i.test(p.categorie_couleur ?? "") ? p.categorie_couleur! : "#64748b";
  return h("span", { class: "pastille", style: `--c:${couleur}` }, p.categorie_nom);
}

/** Quantité avec unité. */
export function quantite(q: number, unite: string): string {
  return `${nombre(q)} ${unite}`;
}

/** Ligne d'historique. */
export function ligneMouvement(m: Mouvement, afficherProduit = true): HTMLElement {
  const info = infoMouvement(m.type);
  let detail: string;
  if (m.type === "transfert") detail = `${m.emplacement_source ?? "—"} → ${m.emplacement_dest ?? "—"}`;
  else if (m.type === "inventaire") detail = t("mouvement.detail_inventaire", { avant: nombre(m.stock_avant), apres: nombre(m.stock_apres) });
  else detail = `${info.signe}${nombre(m.quantite)} (${nombre(m.stock_avant)} → ${nombre(m.stock_apres)})`;
  const contenu = h(
    "div",
    { class: "mouvement-texte" },
    afficherProduit ? h("strong", null, m.produit_nom) : null,
    h("span", { class: "mouvement-detail" }, `${info.libelle} · ${detail}`),
    h(
      "span",
      { class: "discret petit" },
      [dateRelative(m.date), m.utilisateur_nom ? ` · ${m.utilisateur_nom}` : "", m.note ? ` · « ${m.note} »` : ""].join(""),
    ),
  );
  const attrs = { class: `ligne-mouvement type-${m.type}`, title: new Date(m.date).toLocaleString() };
  const pastille = h("span", { class: "icone-mouvement" }, icone(info.icone));
  if (afficherProduit && m.produit_id) {
    return h("a", { ...attrs, href: `#/produit/${m.produit_id}` }, pastille, contenu);
  }
  return h("div", attrs, pastille, contenu);
}

/** Miniature photo d'un produit. */
export function miniature(p: Produit, classe = "miniature"): HTMLElement {
  if (p.photo) {
    return chargerImage(h("img", { class: classe, alt: "", loading: "lazy" }), `/photos/${encodeURIComponent(p.photo)}`, true);
  }
  return h("span", { class: `${classe} miniature-vide` }, icone("stock"));
}

/** Carte produit pour les listes. */
export function carteProduit(p: Produit): HTMLElement {
  return h(
    "a",
    { class: `carte-produit${p.stock_bas ? " stock-bas" : ""}${p.quantite <= 0 ? " rupture" : ""}`, href: `#/produit/${p.id}` },
    miniature(p),
    h(
      "div",
      { class: "carte-produit-texte" },
      h("strong", { class: "carte-produit-nom" }, p.nom),
      h("span", { class: "discret petit code" }, p.code),
      h("div", { class: "etiquettes-ligne" }, pastilleCategorie(p), p.emplacement_nom ? h("span", { class: "discret petit" }, `📍 ${p.emplacement_nom}`) : null),
    ),
    h(
      "div",
      { class: "carte-produit-qte" },
      h("span", { class: "qte" }, nombre(p.quantite)),
      h("span", { class: "unite" }, p.unite),
      p.stock_bas ? h("span", { class: "badge-alerte" }, p.quantite <= 0 ? t("stock.rupture") : t("stock.bas")) : null,
    ),
  );
}

/** Fiche résumée d'un produit (après un scan, en tête de la page produit). */
export function ficheProduit(p: Produit, lienDetail = true): HTMLElement {
  return h(
    "div",
    { class: `fiche-produit${p.stock_bas ? " stock-bas" : ""}` },
    miniature(p, "photo-fiche"),
    h(
      "div",
      { class: "fiche-texte" },
      h("h2", null, p.nom),
      h("div", { class: "discret code" }, p.codes.join(" · ")),
      h("div", { class: "etiquettes-ligne" }, pastilleCategorie(p), p.emplacement_nom ? h("span", null, `📍 ${p.emplacement_nom}`) : null),
      suiviPrix() && p.prix_achat !== null ? h("div", { class: "discret petit" }, t("produit.prix_unitaire", { prix: montant(p.prix_achat, devise()) })) : null,
      lienDetail ? h("a", { href: `#/produit/${p.id}`, class: "lien" }, t("produit.voir_fiche")) : null,
    ),
    h(
      "div",
      { class: "fiche-stock" },
      h("span", { class: "qte-grande" }, nombre(p.quantite)),
      h("span", { class: "unite" }, p.unite),
      p.stock_bas ? h("span", { class: "badge-alerte" }, t("stock.seuil", { seuil: nombre(p.seuil_min) })) : null,
    ),
  );
}

/** Sélecteur de quantité avec boutons − / +. */
export function selecteurQuantite(initiale = 1, pas = 1): { el: HTMLElement; valeur: () => number; definir: (v: number) => void } {
  const champSaisie = h("input", {
    type: "number",
    inputmode: "decimal",
    min: "0",
    step: "any",
    class: "qte-saisie",
    "aria-label": t("mouvement.quantite"),
    props: { value: String(initiale) },
  });
  const lire = () => {
    const v = parseFloat(champSaisie.value.replace(",", "."));
    return Number.isFinite(v) ? v : 0;
  };
  const definir = (v: number) => {
    champSaisie.value = String(Math.max(0, Math.round(v * 1000) / 1000));
  };
  const el = h(
    "div",
    { class: "selecteur-qte" },
    h("button", { class: "btn btn-rond", type: "button", "aria-label": t("mouvement.moins"), on: { click: () => definir(lire() - pas) } }, icone("moins")),
    champSaisie,
    h("button", { class: "btn btn-rond", type: "button", "aria-label": t("mouvement.plus"), on: { click: () => definir(lire() + pas) } }, icone("plus")),
  );
  champSaisie.addEventListener("focus", () => champSaisie.select());
  return { el, valeur: lire, definir };
}

/**
 * Panneau d'actions de stock : quantité, Entrée / Sortie / Inventaire, transfert, note.
 * `surFait` reçoit le produit mis à jour.
 */
export function panneauMouvement(p: Produit, surFait: (p: Produit) => void): HTMLElement {
  if (!peut("utilisateur")) {
    return h("p", { class: "discret" }, t("mouvement.lecture_seule"));
  }
  const qte = selecteurQuantite(1);
  const note = h("input", { type: "text", maxlength: "500", placeholder: t("mouvement.note_placeholder") });
  const emplacement = liste(
    [{ valeur: "", libelle: t("mouvement.choisir_emplacement") }, ...etat.emplacements.filter((e) => e.id !== p.emplacement_id).map((e) => ({ valeur: String(e.id), libelle: e.nom }))],
    "",
  );

  const envoyer = (type: TypeMouvement, bouton: HTMLButtonElement) =>
    occupe(bouton, async () => {
      const corps: Record<string, unknown> = { type, quantite: qte.valeur(), note: note.value };
      if (type === "transfert") {
        if (!emplacement.value) throw new Error(t("mouvement.choisir_emplacement"));
        corps.emplacement_id = Number(emplacement.value);
        corps.quantite = 0;
      }
      try {
        const r = await api<{ produit: Produit; mouvement: Mouvement }>("POST", `/produits/${p.id}/mouvements`, corps);
        bip(true);
        const info = infoMouvement(type);
        toast(
          type === "transfert"
            ? t("mouvement.transfert_ok", { dest: r.produit.emplacement_nom ?? "" })
            : t("mouvement.ok", { type: info.libelle, stock: quantite(r.produit.quantite, r.produit.unite) }),
          "succes",
        );
        note.value = "";
        surFait(r.produit);
      } catch (e) {
        bip(false);
        throw e;
      }
    });

  const bouton = (type: TypeMouvement, classe: string) => {
    const info = infoMouvement(type);
    const b: HTMLButtonElement = h("button", { class: `btn btn-mouvement ${classe}`, type: "button" }, icone(info.icone), h("span", null, info.libelle));
    b.addEventListener("click", () => void envoyer(type, b));
    return b;
  };
  const transfert = h("button", { class: "btn", type: "button" }, icone("transfert"), t("mouvement.deplacer"));
  transfert.addEventListener("click", () => void envoyer("transfert", transfert));

  return h(
    "div",
    { class: "panneau-mouvement" },
    qte.el,
    h("div", { class: "boutons-mouvement" }, bouton("entree", "btn-entree"), bouton("sortie", "btn-sortie"), bouton("inventaire", "btn-inventaire")),
    h("p", { class: "discret petit centre" }, t("mouvement.aide_inventaire")),
    h(
      "details",
      { class: "options-mouvement" },
      h("summary", null, t("mouvement.options")),
      champ(t("mouvement.note"), note),
      etat.emplacements.length
        ? h("div", { class: "champ" }, h("label", null, t("mouvement.deplacer_vers")), h("div", { class: "ligne" }, emplacement, transfert))
        : null,
    ),
  );
}

/** Ligne de champ personnalisé éditable. */
function ligneChamp(c: Champ, surSupprimer: (el: HTMLElement) => void): HTMLElement {
  const el: HTMLElement = h(
    "div",
    { class: "ligne champ-perso" },
    h("input", { type: "text", class: "cle", placeholder: t("produit.champ_cle"), maxlength: "100", props: { value: c.cle } }),
    h("input", { type: "text", class: "valeur", placeholder: t("produit.champ_valeur"), maxlength: "2000", props: { value: c.valeur } }),
  );
  el.appendChild(h("button", { class: "btn-icone", type: "button", "aria-label": t("commun.supprimer"), on: { click: () => surSupprimer(el) } }, icone("supprimer")));
  return el;
}

/**
 * Liste déroulante de catégories ou d'emplacements, avec un bouton « + » pour en
 * créer un nouveau sans quitter le formulaire.
 */
function listeAvecCreation(type: "categories" | "emplacements", select: HTMLSelectElement): HTMLElement {
  const estCategorie = type === "categories";
  const remplir = (choisi: string) => {
    const elements = estCategorie ? etat.categories : etat.emplacements;
    remplacer(
      select,
      h("option", { value: "" }, estCategorie ? t("produit.aucune") : t("produit.aucun")),
      elements.map((e) => h("option", { value: String(e.id), props: { selected: String(e.id) === choisi } }, e.nom)),
    );
    select.value = choisi;
  };
  const creer = () => {
    const nom = h("input", { type: "text", maxlength: "100", required: true });
    const couleur = h("input", { type: "color", props: { value: "#0f766e" } });
    const ok = h("button", { class: "btn btn-primaire", type: "submit" }, t("commun.creer"));
    const f = fenetre(
      t(`reglages.nouveau_${type}`),
      h(
        "form",
        {
          on: {
            submit: (e) => {
              e.preventDefault();
              e.stopPropagation(); // ne pas soumettre le formulaire du produit
              void occupe(ok, async () => {
                const cree = await api<{ id: number }>("POST", `/${type}`, estCategorie ? { nom: nom.value, couleur: couleur.value } : { nom: nom.value });
                await chargerReferentiels();
                remplir(String(cree.id));
                f.fermer();
              });
            },
          },
        },
        champ(t("reglages.nom"), nom),
        estCategorie ? champ(t("reglages.couleur"), couleur) : null,
        h("div", { class: "actions" }, ok),
      ),
    );
  };
  return h(
    "div",
    { class: "ligne" },
    select,
    peut("utilisateur")
      ? h("button", { class: "btn btn-rond", type: "button", title: t(`reglages.nouveau_${type}`), "aria-label": t(`reglages.nouveau_${type}`), on: { click: creer } }, icone("plus"))
      : null,
  );
}

/** Fiche proposée par le serveur d'après une référence (`POST /ia/fiche`). */
export interface FicheProposee {
  nom: string;
  description: string;
  categorie: string | null;
  unite: string | null;
  champs: Champ[];
  images: { donnees: string; source: string }[];
  sources: string[];
  ia: boolean;
  web: boolean;
  erreur_ia: string | null;
}

/** Convertit une image `data:…;base64,…` en Blob (sans `fetch`, bloqué par la CSP). */
export function blobDepuisDataUri(uri: string): Blob {
  const [entete, donnees] = uri.split(",", 2);
  const type = /data:([^;]+)/.exec(entete)?.[1] ?? "image/jpeg";
  const binaire = atob(donnees);
  const octets = new Uint8Array(binaire.length);
  for (let i = 0; i < binaire.length; i++) octets[i] = binaire.charCodeAt(i);
  return new Blob([octets], { type });
}

/** Formulaire de création / modification de produit. */
export function formulaireProduit(
  initial: Produit | null,
  prerempli: Partial<DonneesProduit>,
  surEnregistre: (p: Produit) => void,
  surAnnuler?: () => void,
): HTMLElement {
  const creation = !initial;
  const v = <T,>(a: T | undefined, b: T): T => (a === undefined ? b : a);
  const code = h("input", { type: "text", maxlength: "200", autocomplete: "off", "data-scan": "1", props: { value: v(prerempli.code ?? undefined, initial?.code ?? "") } });
  const nom = h("input", { type: "text", maxlength: "200", required: true, props: { value: v(prerempli.nom, initial?.nom ?? "") } });
  const description = h("textarea", { rows: "2", maxlength: "5000", props: { value: initial?.description ?? "" } });
  const categorie = liste(
    [{ valeur: "", libelle: t("produit.aucune") }, ...etat.categories.map((c) => ({ valeur: String(c.id), libelle: c.nom }))],
    initial?.categorie_id ? String(initial.categorie_id) : "",
  );
  const emplacement = liste(
    [{ valeur: "", libelle: t("produit.aucun") }, ...etat.emplacements.map((e) => ({ valeur: String(e.id), libelle: e.nom }))],
    initial?.emplacement_id ? String(initial.emplacement_id) : "",
  );
  const listeUnites = unites();
  if (initial && !listeUnites.includes(initial.unite)) listeUnites.push(initial.unite);
  const unite = liste(listeUnites.map((u) => ({ valeur: u, libelle: u })), initial?.unite ?? listeUnites[0]);
  const qte = h("input", { type: "number", inputmode: "decimal", min: "0", step: "any", props: { value: String(prerempli.quantite ?? 0) } });
  const seuil = h("input", { type: "number", inputmode: "decimal", min: "0", step: "any", props: { value: String(initial?.seuil_min ?? 0) } });
  const prix = h("input", { type: "number", inputmode: "decimal", min: "0", step: "0.01", props: { value: initial?.prix_achat ?? "" } });
  const secondaires = h("textarea", {
    rows: "2",
    "data-scan": "1",
    placeholder: t("produit.codes_secondaires_aide"),
    props: { value: initial ? initial.codes.filter((c) => c !== initial.code).join("\n") : "" },
  });
  const suggestion = h("p", { class: "suggestion-code petit", hidden: true });
  const propositions = h("div", { class: "propositions-fiche", hidden: true });
  /** Photo trouvée sur Internet et choisie (data URI), enregistrée avec l'article. */
  let photoChoisie: string | null = null;
  /** Catégorie proposée qui n'existe pas encore : créée à l'enregistrement. */
  let categorieACreer: string | null = null;
  const zoneChamps = h("div", { class: "champs-perso" });
  const ajouterChamp = (c: Champ) => zoneChamps.appendChild(ligneChamp(c, (el) => el.remove()));
  (initial?.champs ?? []).forEach(ajouterChamp);

  // Fiche proposée d'après la référence (bases ouvertes, Internet, IA).
  const appliquerFiche = (f: FicheProposee, auto: boolean) => {
    const rien = !f.nom && !f.images.length && !f.categorie;
    if (rien) {
      suggestion.hidden = false;
      suggestion.classList.add("introuvable");
      suggestion.textContent = t("produit.fiche_rien");
      return;
    }
    suggestion.classList.remove("introuvable");
    if (f.nom && (!nom.value || !auto)) nom.value = f.nom;
    if (f.description && !description.value) description.value = f.description;
    if (f.unite && creation && Array.from(unite.options).some((o) => o.value === f.unite)) unite.value = f.unite;
    const cles = new Set(Array.from(zoneChamps.querySelectorAll<HTMLInputElement>(".cle")).map((c) => c.value.trim().toLowerCase()));
    const nouveaux = f.champs.filter((c) => !cles.has(c.cle.toLowerCase()));
    nouveaux.forEach(ajouterChamp);
    if (nouveaux.length) zoneChamps.closest("details")?.setAttribute("open", "");
    suggestion.textContent = t("produit.fiche_trouvee", { sources: f.sources.join(", ") || "Internet" }) + (f.ia || !f.erreur_ia ? "" : ` (${f.erreur_ia})`);
    const blocs: HTMLElement[] = [];
    // Catégorie proposée.
    if (f.categorie) {
      const existante = etat.categories.find((c) => c.nom === f.categorie);
      if (existante) {
        if (!categorie.value) categorie.value = String(existante.id);
        blocs.push(h("p", { class: "petit discret" }, t("produit.categorie_proposee", { nom: existante.nom })));
      } else if (peut("utilisateur")) {
        // Catégorie nouvelle : créée à l'enregistrement (case cochée par défaut).
        const caseCat = h("input", { type: "checkbox", props: { checked: !categorie.value } });
        categorieACreer = caseCat.checked ? f.categorie : null;
        const nomCat = f.categorie;
        caseCat.addEventListener("change", () => (categorieACreer = caseCat.checked ? nomCat : null));
        categorie.addEventListener("change", () => {
          if (categorie.value) {
            caseCat.checked = false;
            categorieACreer = null;
          }
        });
        blocs.push(h("label", { class: "case categorie-proposee" }, caseCat, h("span", null, t("produit.creer_categorie_auto", { nom: f.categorie }))));
      }
    }
    // Photos : l'utilisateur touche celle qui correspond.
    if (f.images.length) {
      const note = h("p", { class: "petit discret" }, t("produit.photos_trouvees"));
      const vignettes: HTMLButtonElement[] = [];
      const choisir = (b: HTMLButtonElement | null, donnees: string | null) => {
        photoChoisie = donnees;
        vignettes.forEach((v) => v.classList.toggle("choisie", v === b));
        note.textContent = donnees ? t("produit.photo_choisie") : t("produit.photos_trouvees");
      };
      const aucune = h("button", { class: "vignette-web aucune", type: "button" }, t("produit.aucune_photo"));
      aucune.addEventListener("click", () => choisir(aucune, null));
      vignettes.push(aucune);
      for (const img of f.images) {
        const b = h("button", { class: "vignette-web", type: "button", title: img.source }, h("img", { src: img.donnees, alt: "" }), h("span", null, img.source));
        b.addEventListener("click", () => choisir(b, img.donnees));
        vignettes.push(b);
      }
      blocs.push(note, h("div", { class: "vignettes-web" }, vignettes));
      // Sans photo existante, la première est présélectionnée.
      if (!initial?.photo) choisir(vignettes[1], f.images[0].donnees);
    }
    if (!f.ia) blocs.push(h("p", { class: "petit discret" }, t("produit.fiche_sans_ia")));
    remplacer(propositions, blocs);
    propositions.hidden = blocs.length === 0;
  };
  const chercherFiche = async (auto: boolean) => {
    const reference = code.value.trim();
    if (!reference && !nom.value.trim()) {
      suggestion.hidden = false;
      suggestion.textContent = t("produit.chercher_vide");
      return;
    }
    suggestion.hidden = false;
    suggestion.textContent = t("produit.recherche_en_cours");
    const f = await api<FicheProposee>("POST", "/ia/fiche", { reference, nom: auto ? "" : nom.value.trim() });
    appliquerFiche(f, auto);
  };
  const chercherWeb = h("button", { class: "btn", type: "button", title: t("produit.chercher_web_aide") }, icone("recherche"), t("produit.chercher_web"));
  chercherWeb.addEventListener("click", () => void occupe(chercherWeb, () => chercherFiche(false)));
  // Article inconnu : on cherche tout de suite d'après le code scanné et on pré-remplit
  // le formulaire (à vérifier). Les codes internes Scantock sont ignorés par le serveur.
  if (creation && code.value.trim().length >= 3 && !nom.value) {
    void chercherFiche(true).catch(() => {
      suggestion.hidden = true;
    });
  }

  const genererCode = h("button", { class: "btn", type: "button", title: t("produit.generer_code_aide") }, t("produit.generer_code"));
  genererCode.addEventListener("click", () =>
    void occupe(genererCode, async () => {
      const r = await api<{ code: string }>("POST", "/codes/interne");
      code.value = r.code;
    }),
  );
  const scannerCode = cameraDisponible()
    ? h(
        "button",
        {
          class: "btn-icone",
          type: "button",
          "aria-label": t("scan.scanner_code"),
          on: {
            click: () =>
              void scannerCamera({
                surCode: (c) => {
                  code.value = c;
                },
              }).catch((e) => toast(String(e?.message ?? e), "erreur")),
          },
        },
        icone("camera"),
      )
    : null;

  const enregistrer = h("button", { class: "btn btn-primaire btn-large", type: "submit" }, creation ? t("produit.creer") : t("commun.enregistrer"));
  const nombreOuNull = (s: string) => {
    const x = parseFloat(s.replace(",", "."));
    return Number.isFinite(x) ? x : null;
  };
  const form: HTMLFormElement = h(
    "form",
    {
      class: "formulaire",
      on: {
        submit: (e) => {
          e.preventDefault();
          void occupe(enregistrer, async () => {
            const champs: Champ[] = Array.from(zoneChamps.querySelectorAll<HTMLElement>(".champ-perso"))
              .map((l) => ({
                cle: (l.querySelector(".cle") as HTMLInputElement).value.trim(),
                valeur: (l.querySelector(".valeur") as HTMLInputElement).value.trim(),
              }))
              .filter((c) => c.cle);
            if (categorieACreer && !categorie.value) {
              const existante = etat.categories.find((c) => c.nom.toLowerCase() === categorieACreer?.toLowerCase());
              const id = existante ? existante.id : (await api<{ id: number }>("POST", "/categories", { nom: categorieACreer, couleur: "#0f766e" })).id;
              if (!existante) await chargerReferentiels();
              remplacer(categorie, h("option", { value: "" }, t("produit.aucune")), etat.categories.map((c) => h("option", { value: String(c.id) }, c.nom)));
              categorie.value = String(id);
              categorieACreer = null;
            }
            const donnees: DonneesProduit = {
              code: code.value.trim() || null,
              codes_secondaires: secondaires.value
                .split(/[\n,;]+/)
                .map((s) => s.trim())
                .filter(Boolean),
              nom: nom.value,
              description: description.value,
              categorie_id: categorie.value ? Number(categorie.value) : null,
              emplacement_id: emplacement.value ? Number(emplacement.value) : null,
              unite: unite.value,
              seuil_min: nombreOuNull(seuil.value) ?? 0,
              prix_achat: nombreOuNull(prix.value),
              champs,
            };
            if (creation) donnees.quantite = nombreOuNull(qte.value) ?? 0;
            let p: Produit;
            try {
              p = initial
                ? await api<Produit>("PUT", `/produits/${initial.id}`, donnees)
                : await api<Produit>("POST", "/produits", donnees);
            } catch (e) {
              // Même nom qu'un article existant : pas de doublon. Si un code a été
              // scanné, on propose de l'ajouter à l'article existant.
              if (!(e instanceof ErreurApi) || e.code !== "nom_existant" || !e.produitId) throw e;
              const existantId = e.produitId;
              const nouveauCode = donnees.code;
              if (creation && nouveauCode) {
                const ok = await confirmer(`${e.message} ${t("produit.doublon_ajouter_code", { code: nouveauCode })}`, t("produit.doublon_ajouter"));
                if (!ok) return;
                const existant = await api<Produit>("POST", `/produits/${existantId}/codes`, { code: nouveauCode });
                toast(t("produit.doublon_code_ajoute", { code: nouveauCode, nom: existant.nom }), "succes");
                surEnregistre(existant);
                return;
              }
              const voir = await confirmer(e.message, t("produit.doublon_voir"));
              if (voir) allerA(`produit/${existantId}`);
              return;
            }
            if (photoChoisie) {
              try {
                p = await apiFichier<Produit>("POST", `/produits/${p.id}/photo`, blobDepuisDataUri(photoChoisie), "application/octet-stream");
              } catch {
                toast(t("produit.photo_web_erreur"), "erreur");
              }
            }
            toast(creation ? t("produit.cree") : t("produit.enregistre"), "succes");
            surEnregistre(p);
          });
        },
      },
    },
    suggestion,
    propositions,
    champ(t("produit.nom"), nom),
    h(
      "div",
      { class: "champ" },
      h("label", { for: "code-produit" }, t("produit.code")),
      h("div", { class: "ligne" }, Object.assign(code, { id: "code-produit" }), scannerCode, genererCode),
      h("small", { class: "aide" }, t("produit.code_aide")),
      h("div", { class: "ligne ligne-chercher-web" }, chercherWeb, h("small", { class: "aide" }, t("produit.chercher_web_aide"))),
    ),
    h(
      "div",
      { class: "grille-2" },
      h("div", { class: "champ" }, h("label", { for: "categorie-produit" }, t("produit.categorie")), listeAvecCreation("categories", Object.assign(categorie, { id: "categorie-produit" }))),
      h("div", { class: "champ" }, h("label", { for: "emplacement-produit" }, t("produit.emplacement")), listeAvecCreation("emplacements", Object.assign(emplacement, { id: "emplacement-produit" }))),
    ),
    h(
      "div",
      { class: "grille-3" },
      creation ? champ(t("produit.quantite_initiale"), qte) : null,
      champ(t("produit.unite"), unite),
      champ(t("produit.seuil_min"), seuil, t("produit.seuil_aide")),
      // Masqué (mais conservé) si le suivi des prix est désactivé.
      Object.assign(champ(t("produit.prix_achat", { devise: devise() }), prix), { hidden: !suiviPrix() }),
    ),
    champ(t("produit.description"), description),
    h(
      "details",
      { class: "bloc-details", open: !!initial && (initial.codes.length > 1 || initial.champs.length > 0) },
      h("summary", null, t("produit.plus_options")),
      champ(t("produit.codes_secondaires"), secondaires),
      h(
        "div",
        { class: "champ" },
        h("label", null, t("produit.champs_perso")),
        zoneChamps,
        h("button", { class: "btn btn-petit", type: "button", on: { click: () => ajouterChamp({ cle: "", valeur: "" }) } }, icone("plus"), t("produit.ajouter_champ")),
      ),
    ),
    h(
      "div",
      { class: "actions" },
      surAnnuler ? h("button", { class: "btn", type: "button", on: { click: surAnnuler } }, t("commun.annuler")) : null,
      enregistrer,
    ),
  );
  setTimeout(() => (nom.value ? enregistrer : nom).focus(), 50);
  return form;
}

/** En-tête de page avec titre et actions. */
export function entetePage(titre: string, ...actions: Enfant[]): HTMLElement {
  return h("div", { class: "entete-page" }, h("h1", null, titre), h("div", { class: "actions-page" }, actions));
}

/** Message « liste vide ». */
export function vide(message: string, ...actions: Enfant[]): HTMLElement {
  return h("div", { class: "vide" }, h("p", null, message), actions);
}

/** Bouton qui mène à une route. */
export function boutonLien(libelle: string, route: string, nomIcone?: string, classe = "btn"): HTMLButtonElement {
  return h("button", { class: classe, type: "button", on: { click: () => allerA(route) } }, nomIcone ? icone(nomIcone) : null, libelle);
}

/** Remplace le contenu d'un conteneur par un indicateur de chargement. */
export function chargement(conteneur: HTMLElement): void {
  remplacer(conteneur, h("div", { class: "chargement" }, h("span", { class: "spinner" }), t("commun.chargement")));
}
