// Petits utilitaires DOM.
//
// Tout le texte est inséré via des nœuds texte (jamais via innerHTML) :
// les données venant du serveur ne peuvent pas injecter de HTML (pas de XSS).

import { t } from "./i18n";

export type Enfant = Node | string | number | null | undefined | false | Enfant[];

type Ecouteurs = { [K in keyof HTMLElementEventMap]?: (e: HTMLElementEventMap[K]) => void };

export interface Attributs {
  class?: string;
  style?: string;
  on?: Ecouteurs;
  /** Propriétés DOM affectées directement (value, checked, disabled...). */
  props?: Record<string, unknown>;
  [attribut: string]: unknown;
}

/** Ajoute des enfants (texte ou nœuds) à un élément. */
export function ajouter(parent: Node, ...enfants: Enfant[]): void {
  for (const e of enfants) {
    if (e === null || e === undefined || e === false) continue;
    if (Array.isArray(e)) ajouter(parent, ...e);
    else if (e instanceof Node) parent.appendChild(e);
    else parent.appendChild(document.createTextNode(String(e)));
  }
}

/** Crée un élément HTML : `h("button", { class: "btn", on: { click } }, "Texte")`. */
export function h<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  attrs: Attributs | null = null,
  ...enfants: Enfant[]
): HTMLElementTagNameMap[K] {
  const el = document.createElement(tag);
  if (attrs) {
    for (const [cle, valeur] of Object.entries(attrs)) {
      if (valeur === undefined || valeur === null || valeur === false) continue;
      if (cle === "on") {
        for (const [evt, fn] of Object.entries(valeur as Record<string, EventListener>)) {
          el.addEventListener(evt, fn);
        }
      } else if (cle === "props") {
        Object.assign(el, valeur);
      } else if (valeur === true) {
        el.setAttribute(cle, "");
      } else {
        el.setAttribute(cle, String(valeur));
      }
    }
  }
  ajouter(el, ...enfants);
  return el;
}

/** Vide un élément puis y place de nouveaux enfants. */
export function remplacer(parent: Element, ...enfants: Enfant[]): void {
  parent.replaceChildren();
  ajouter(parent, ...enfants);
}

/** Échappe du texte pour un contexte HTML (utile pour les impressions générées). */
export function echapper(s: string): string {
  return s.replace(/[&<>"']/g, (c) =>
    c === "&" ? "&amp;" : c === "<" ? "&lt;" : c === ">" ? "&gt;" : c === '"' ? "&quot;" : "&#39;",
  );
}

// ---------------------------------------------------------------- Icônes

/** Icônes SVG (constantes du code, jamais de données utilisateur). */
const ICONES: Record<string, string> = {
  accueil: '<path d="M3 11 12 4l9 7v9a1 1 0 0 1-1 1h-5v-6H9v6H4a1 1 0 0 1-1-1z"/>',
  scanner:
    '<path d="M3 7V5a2 2 0 0 1 2-2h2M17 3h2a2 2 0 0 1 2 2v2M21 17v2a2 2 0 0 1-2 2h-2M7 21H5a2 2 0 0 1-2-2v-2"/><path d="M7 8v8M10 8v8M13 8v8M17 8v8"/>',
  stock: '<path d="m3 7 9-4 9 4-9 4zM3 7v10l9 4 9-4V7M12 11v10"/>',
  historique: '<path d="M3 12a9 9 0 1 0 3-6.7L3 8"/><path d="M3 3v5h5M12 7v5l3 3"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  moins: '<path d="M5 12h14"/>',
  menu: '<path d="M4 6h16M4 12h16M4 18h16"/>',
  etiquette:
    '<path d="M20.6 13.4 13.4 20.6a2 2 0 0 1-2.8 0L3 13V3h10l7.6 7.6a2 2 0 0 1 0 2.8z"/><circle cx="7.5" cy="7.5" r="1.5"/>',
  reglages:
    '<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"/>',
  utilisateurs:
    '<path d="M17 21v-2a4 4 0 0 0-4-4H5a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M23 21v-2a4 4 0 0 0-3-3.9M16 3.1a4 4 0 0 1 0 7.8"/>',
  sortie: '<path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4M16 17l5-5-5-5M21 12H9"/>',
  camera:
    '<path d="M23 19a2 2 0 0 1-2 2H3a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4l2-3h6l2 3h4a2 2 0 0 1 2 2z"/><circle cx="12" cy="13" r="4"/>',
  fermer: '<path d="M18 6 6 18M6 6l12 12"/>',
  recherche: '<circle cx="11" cy="11" r="7"/><path d="m21 21-4.3-4.3"/>',
  alerte:
    '<path d="M10.3 3.9 1.8 18a2 2 0 0 0 1.7 3h17a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0zM12 9v4M12 17h.01"/>',
  modifier: '<path d="M12 20h9M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z"/>',
  supprimer: '<path d="M3 6h18M8 6V4h8v2M19 6l-1 14H6L5 6"/>',
  retour: '<path d="m15 18-6-6 6-6"/>',
  imprimer: '<path d="M6 9V2h12v7M6 18H4a2 2 0 0 1-2-2v-5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2v5a2 2 0 0 1-2 2h-2"/><path d="M6 14h12v8H6z"/>',
  telecharger: '<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M7 10l5 5 5-5M12 15V3"/>',
  envoyer: '<path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4M17 8l-5-5-5 5M12 3v12"/>',
  transfert: '<path d="M17 3l4 4-4 4M3 7h18M7 21l-4-4 4-4M21 17H3"/>',
  inventaire: '<path d="M9 11l3 3 8-8"/><path d="M20 12v7a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h11"/>',
  serveur: '<rect x="2" y="3" width="20" height="8" rx="2"/><rect x="2" y="13" width="20" height="8" rx="2"/><path d="M6 7h.01M6 17h.01"/>',
  wifi: '<path d="M5 12.6a10 10 0 0 1 14 0M8.5 16.1a5 5 0 0 1 7 0M2 8.8a15 15 0 0 1 20 0M12 20h.01"/>',
  qr: '<rect x="3" y="3" width="7" height="7"/><rect x="14" y="3" width="7" height="7"/><rect x="3" y="14" width="7" height="7"/><path d="M14 14h3v3h-3zM20 14v.01M14 20h.01M17 17h4v4h-4"/>',
  photo: '<rect x="3" y="3" width="18" height="18" rx="2"/><circle cx="8.5" cy="8.5" r="1.5"/><path d="m21 15-5-5L5 21"/>',
  verrou: '<rect x="3" y="11" width="18" height="11" rx="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/>',
  rafale: '<path d="M13 2 3 14h9l-1 8 10-12h-9z"/>',
  idee: '<path d="M9 18h6M10 22h4M12 2a7 7 0 0 0-4 12.7c.6.5 1 1.3 1 2.3h6c0-1 .4-1.8 1-2.3A7 7 0 0 0 12 2z"/>',
  ok: '<path d="M20 6 9 17l-5-5"/>',
  livraison: '<path d="M1 4h14v12H1zM15 8h4l3 4v4h-7z"/><circle cx="5.5" cy="18.5" r="2"/><circle cx="18.5" cy="18.5" r="2"/>',
  info: '<circle cx="12" cy="12" r="10"/><path d="M12 16v-4M12 8h.01"/>',
  aide: '<circle cx="12" cy="12" r="10"/><path d="M9.1 9a3 3 0 0 1 5.8 1c0 2-3 3-3 3M12 17h.01"/>',
};

/** Crée une icône SVG. */
export function icone(nom: string, classe = "icone"): SVGSVGElement {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("class", classe);
  svg.setAttribute("aria-hidden", "true");
  svg.setAttribute("fill", "none");
  svg.setAttribute("stroke", "currentColor");
  svg.setAttribute("stroke-width", "2");
  svg.setAttribute("stroke-linecap", "round");
  svg.setAttribute("stroke-linejoin", "round");
  // Contenu constant défini ci-dessus : sûr.
  const doc = new DOMParser().parseFromString(
    `<svg xmlns="http://www.w3.org/2000/svg">${ICONES[nom] ?? ""}</svg>`,
    "image/svg+xml",
  );
  for (const n of Array.from(doc.documentElement.childNodes)) svg.appendChild(document.importNode(n, true));
  return svg;
}

// --------------------------------------------------------- Notifications

let zoneToasts: HTMLElement | null = null;

export type TypeToast = "info" | "succes" | "erreur" | "alerte";

export interface OptionsToast {
  /** Titre en gras au-dessus du message. */
  titre?: string;
  /** Bouton d'action (ex. « Voir »). */
  action?: { libelle: string; surClic: () => void };
}

const ICONE_TOAST: Record<TypeToast, string> = { info: "info", succes: "ok", erreur: "alerte", alerte: "alerte" };
/** Nombre maximal de notifications empilées à l'écran. */
const TOASTS_MAX = 4;

/**
 * Affiche une notification éphémère : icône, titre facultatif, message, bouton d'action
 * facultatif et croix de fermeture. Elle se ferme seule ; le compte à rebours s'arrête
 * tant que la souris est dessus.
 */
export function toast(message: string, type: TypeToast = "info", duree = 3500, options: OptionsToast = {}): void {
  if (!zoneToasts) {
    zoneToasts = h("div", { class: "toasts", role: "status", "aria-live": "polite" });
    document.body.appendChild(zoneToasts);
  }
  let ferme = false;
  const fermer = () => {
    if (ferme) return;
    ferme = true;
    el.classList.add("sortie");
    setTimeout(() => el.remove(), 250);
  };
  const barre = h("div", { class: "toast-barre" });
  barre.style.animationDuration = `${duree}ms`;
  barre.addEventListener("animationend", fermer);
  const el = h(
    "div",
    { class: `toast toast-${type}`, role: type === "erreur" ? "alert" : "status" },
    h("span", { class: "toast-icone" }, icone(ICONE_TOAST[type])),
    h(
      "div",
      { class: "toast-textes" },
      options.titre ? h("strong", { class: "toast-titre" }, options.titre) : null,
      h("span", { class: "toast-message" }, message),
    ),
    options.action
      ? h(
          "button",
          {
            class: "toast-action",
            type: "button",
            on: {
              click: () => {
                options.action?.surClic();
                fermer();
              },
            },
          },
          options.action.libelle,
        )
      : null,
    h("button", { class: "toast-fermer", type: "button", "aria-label": t("commun.fermer"), on: { click: fermer } }, icone("fermer")),
    barre,
  );
  zoneToasts.appendChild(el);
  // Trop de notifications : on retire les plus anciennes.
  const toutes = Array.from(zoneToasts.querySelectorAll<HTMLElement>(".toast:not(.sortie)"));
  for (const vieux of toutes.slice(0, Math.max(0, toutes.length - TOASTS_MAX))) {
    vieux.classList.add("sortie");
    setTimeout(() => vieux.remove(), 250);
  }
}

/** Affiche une erreur (objet Error ou texte). */
export function toastErreur(e: unknown): void {
  const msg = e instanceof Error ? e.message : String(e);
  toast(msg, "erreur", 5000);
}

// ---------------------------------------------------------------- Fenêtres

export interface Fenetre {
  fermer: () => void;
  corps: HTMLElement;
}

/** Ouvre une fenêtre modale. */
export function fenetre(titre: string, contenu: Enfant, options: { large?: boolean; surFermeture?: () => void } = {}): Fenetre {
  const corps = h("div", { class: "modale-corps" }, contenu);
  const fond = h("div", { class: "modale-fond" });
  const precedent = document.activeElement as HTMLElement | null;
  const fermer = () => {
    fond.remove();
    document.removeEventListener("keydown", surTouche);
    options.surFermeture?.();
    precedent?.focus?.();
  };
  const surTouche = (e: KeyboardEvent) => {
    if (e.key === "Escape") fermer();
  };
  const boite = h(
    "div",
    { class: `modale${options.large ? " modale-large" : ""}`, role: "dialog", "aria-modal": "true", "aria-label": titre },
    h(
      "div",
      { class: "modale-entete" },
      h("h2", null, titre),
      h("button", { class: "btn-icone", "aria-label": t("commun.fermer"), on: { click: fermer } }, icone("fermer")),
    ),
    corps,
  );
  fond.appendChild(boite);
  fond.addEventListener("mousedown", (e) => {
    if (e.target === fond) fermer();
  });
  document.addEventListener("keydown", surTouche);
  document.body.appendChild(fond);
  const premier = boite.querySelector<HTMLElement>("input, select, textarea, button.btn");
  premier?.focus();
  return { fermer, corps };
}

/** Demande une confirmation. */
export function confirmer(message: string, libelleOk = t("commun.confirmer"), danger = false): Promise<boolean> {
  return new Promise((resoudre) => {
    let repondu = false;
    const f = fenetre(
      t("commun.confirmation"),
      [
        h("p", null, message),
        h(
          "div",
          { class: "actions" },
          h("button", { class: "btn", on: { click: () => { repondu = true; f.fermer(); resoudre(false); } } }, t("commun.annuler")),
          h(
            "button",
            { class: `btn ${danger ? "btn-danger" : "btn-primaire"}`, on: { click: () => { repondu = true; f.fermer(); resoudre(true); } } },
            libelleOk,
          ),
        ),
      ],
      { surFermeture: () => { if (!repondu) resoudre(false); } },
    );
  });
}

// ------------------------------------------------------------- Formulaires

/** Champ de formulaire avec libellé. */
export function champ(libelle: string, controle: HTMLElement, aide?: string): HTMLElement {
  const id = controle.id || `c-${Math.random().toString(36).slice(2, 9)}`;
  controle.id = id;
  return h(
    "div",
    { class: "champ" },
    h("label", { for: id }, libelle),
    controle,
    aide ? h("small", { class: "aide" }, aide) : null,
  );
}

/** Liste déroulante. */
export function liste(
  options: { valeur: string; libelle: string }[],
  valeur: string | null | undefined,
  attrs: Attributs = {},
): HTMLSelectElement {
  const sel = h("select", attrs);
  for (const o of options) {
    const opt = h("option", { value: o.valeur }, o.libelle);
    if (o.valeur === (valeur ?? "")) opt.selected = true;
    sel.appendChild(opt);
  }
  return sel;
}

/** Bouton occupé pendant une action asynchrone. */
export async function occupe<T>(bouton: HTMLButtonElement | null, action: () => Promise<T>): Promise<T | undefined> {
  if (bouton) {
    if (bouton.disabled) return undefined;
    bouton.disabled = true;
    bouton.classList.add("occupe");
  }
  try {
    return await action();
  } catch (e) {
    toastErreur(e);
    return undefined;
  } finally {
    if (bouton) {
      bouton.disabled = false;
      bouton.classList.remove("occupe");
    }
  }
}

/** Retarde l'exécution d'une fonction (recherche au fil de la frappe). */
export function differer<A extends unknown[]>(fn: (...a: A) => void, ms = 250): (...a: A) => void {
  let minuteur: ReturnType<typeof setTimeout> | undefined;
  return (...a: A) => {
    clearTimeout(minuteur);
    minuteur = setTimeout(() => fn(...a), ms);
  };
}
