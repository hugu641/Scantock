// Tutoriel interactif : met en lumière les éléments de l'interface, explique à quoi
// ils servent et demande parfois de cliquer dessus pour avancer. Il se lance tout
// seul à la première connexion d'un nouveau compte, et à tout moment avec le bouton
// « Tuto » de l'en-tête.

import { api, urlServeur } from "./api";
import { estOrdinateur } from "./appairage";
import { h, icone, remplacer } from "./dom";
import { etat, peut } from "./etat";
import { t } from "./i18n";
import { allerA } from "./navigation";
import { estTauri, ouvrirExterne } from "./plateforme";

interface Etape {
  /** Sélecteurs CSS : le premier élément visible est mis en lumière. Aucun : bulle centrée. */
  cibles?: string[];
  /** Page à afficher avant l'étape (sans le « # / »). */
  route?: string;
  titre: string;
  texte: string;
  /** L'utilisateur doit cliquer sur l'élément pour continuer. */
  cliquer?: boolean;
  /** Bouton supplémentaire dans la bulle. */
  extra?: () => HTMLElement;
}

/** Chemin du guide PDF livré avec l'interface. */
export const GUIDE_PDF = "guide-scantock.pdf";

/** Ouvre le guide PDF (téléchargement dans le navigateur, navigateur externe dans l'application). */
export function ouvrirGuidePdf(): void {
  if (estTauri) void ouvrirExterne(`${urlServeur()}/${GUIDE_PDF}`);
  else window.open(GUIDE_PDF, "_blank", "noopener");
}

function boutonGuide(): HTMLElement {
  return h("button", { class: "btn", type: "button", on: { click: ouvrirGuidePdf } }, icone("telecharger"), t("tuto.guide_pdf"));
}

/** Liens de navigation : barre latérale (PC) ou barre du bas / menu « Plus » (téléphone). */
const nav = (route: string) => [`.navigation > a[data-route="${route}"]`, `.nav-secondaire a[data-route="${route}"]`, ".nav-plus"];

function etapes(): Etape[] {
  const pc = estOrdinateur();
  const modifie = peut("utilisateur");
  const liste: (Etape | false)[] = [
    { titre: t("tuto.bienvenue_titre", { nom: etat.utilisateur?.nom ?? "" }), texte: t("tuto.bienvenue") },
    { route: "", cibles: ['[data-tuto="tuiles"]'], titre: t("tuto.tuiles_titre"), texte: t("tuto.tuiles") },
    modifie && { route: "", cibles: ['[data-tuto="scanner-accueil"]'], titre: t("tuto.grand_scan_titre"), texte: t(pc ? "tuto.grand_scan_pc" : "tuto.grand_scan_mobile") },
    { cibles: nav("stock").slice(0, 1), titre: t("tuto.stock_titre"), texte: t("tuto.stock_cliquer"), cliquer: true },
    { route: "stock", cibles: ['[data-tuto="recherche"]'], titre: t("tuto.recherche_titre"), texte: t("tuto.recherche") },
    modifie && { route: "stock", cibles: ['[data-tuto="nouveau-produit"]'], titre: t("tuto.nouveau_titre"), texte: t("tuto.nouveau") },
    modifie && { route: "stock", cibles: ['[data-tuto="importer"]'], titre: t("tuto.import_titre"), texte: t("tuto.import") },
    modifie && { cibles: nav("scanner").slice(0, 1), titre: t("tuto.scanner_titre"), texte: t("tuto.scanner_cliquer"), cliquer: true },
    modifie && { route: "scanner", cibles: ['[data-tuto="modes"]'], titre: t("tuto.modes_titre"), texte: t("tuto.modes") },
    modifie && { route: "scanner", cibles: ['[data-tuto="saisie"]'], titre: t("tuto.saisie_titre"), texte: t("tuto.saisie") },
    modifie && pc && { route: "scanner", cibles: ['[data-tuto="telephone"]'], titre: t("tuto.telephone_titre"), texte: t("tuto.telephone") },
    modifie && !pc && { route: "scanner", cibles: ['[data-tuto="camera"]'], titre: t("tuto.camera_titre"), texte: t("tuto.camera") },
    { cibles: nav("historique").slice(0, 1), titre: t("tuto.historique_titre"), texte: t("tuto.historique_cliquer"), cliquer: true },
    { route: "historique", cibles: [".page"], titre: t("tuto.historique_page_titre"), texte: t("tuto.historique_page") },
    { cibles: nav("etiquettes").slice(1), titre: t("tuto.etiquettes_titre"), texte: t("tuto.etiquettes") },
    { cibles: nav("reglages").slice(1), titre: t("tuto.reglages_titre"), texte: t(peut("admin") ? "tuto.reglages_admin" : "tuto.reglages") },
    peut("admin") && { cibles: nav("utilisateurs").slice(1), titre: t("tuto.utilisateurs_titre"), texte: t("tuto.utilisateurs") },
    { cibles: ['[data-tuto="bouton-tuto"]'], titre: t("tuto.revoir_titre"), texte: t("tuto.revoir") },
    { route: "", titre: t("tuto.fin_titre"), texte: t("tuto.fin"), extra: boutonGuide },
  ];
  return liste.filter((e): e is Etape => !!e);
}

/** Premier élément visible parmi les sélecteurs. */
function trouver(cibles: string[]): HTMLElement | null {
  for (const s of cibles) {
    for (const el of Array.from(document.querySelectorAll<HTMLElement>(s))) {
      const r = el.getBoundingClientRect();
      if (r.width > 0 && r.height > 0 && getComputedStyle(el).visibility !== "hidden") return el;
    }
  }
  return null;
}

/** Attend qu'un élément apparaisse (changement de page). */
async function attendre(cibles: string[], ms = 4000): Promise<HTMLElement | null> {
  const fin = Date.now() + ms;
  for (;;) {
    const el = trouver(cibles);
    if (el || Date.now() > fin) return el;
    await new Promise((r) => setTimeout(r, 80));
  }
}

const routeActuelle = () => window.location.hash.replace(/^#\/?/, "").split("?")[0];

let actif: { fermer: (vu: boolean) => void } | null = null;

/** Lance le tutoriel (sans effet s'il est déjà ouvert). */
export function lancerTutoriel(): void {
  if (actif) return;
  const liste = etapes();
  let index = 0;
  let cible: HTMLElement | null = null;
  let surClic: ((e: Event) => void) | null = null;
  let boucle = 0;
  let generation = 0;

  // Projecteur (trou lumineux) + quatre panneaux qui bloquent les clics autour.
  const projecteur = h("div", { class: "tuto-projecteur" });
  const panneaux = [0, 1, 2, 3].map(() => h("div", { class: "tuto-bloque" }));
  const couvercle = h("div", { class: "tuto-bloque" });
  const main = h("div", { class: "tuto-main", "aria-hidden": "true" }, "👆");
  const bulle = h("div", { class: "tuto-bulle", role: "dialog", "aria-modal": "true", tabindex: "-1" });
  const racine = h("div", { class: "tuto" }, projecteur, ...panneaux, couvercle, main, bulle);
  document.body.appendChild(racine);

  const fermer = (vu: boolean) => {
    generation++;
    cancelAnimationFrame(boucle);
    detacherClic();
    document.removeEventListener("keydown", surTouche, true);
    racine.remove();
    actif = null;
    if (vu) void api("PUT", "/moi/tutoriel", { vu: true }).catch(() => undefined);
  };
  actif = { fermer };

  const detacherClic = () => {
    if (cible && surClic) cible.removeEventListener("click", surClic, true);
    surClic = null;
  };

  /** Recalcule les positions (défilement, redimensionnement, contenu qui bouge). */
  const placer = () => {
    const marge = 6;
    const lw = window.innerWidth;
    const lh = window.innerHeight;
    if (cible && cible.isConnected) {
      const r = cible.getBoundingClientRect();
      const x = Math.max(0, r.left - marge);
      const y = Math.max(0, r.top - marge);
      const w = Math.min(lw - x, r.width + marge * 2);
      const hh = Math.min(lh - y, r.height + marge * 2);
      Object.assign(projecteur.style, { display: "block", left: `${x}px`, top: `${y}px`, width: `${w}px`, height: `${hh}px` });
      const [haut, bas, gauche, droite] = panneaux;
      Object.assign(haut.style, { left: "0", top: "0", width: "100%", height: `${y}px` });
      Object.assign(bas.style, { left: "0", top: `${y + hh}px`, width: "100%", height: `${Math.max(0, lh - y - hh)}px` });
      Object.assign(gauche.style, { left: "0", top: `${y}px`, width: `${x}px`, height: `${hh}px` });
      Object.assign(droite.style, { left: `${x + w}px`, top: `${y}px`, width: `${Math.max(0, lw - x - w)}px`, height: `${hh}px` });
      Object.assign(couvercle.style, { display: liste[index].cliquer ? "none" : "block", left: `${x}px`, top: `${y}px`, width: `${w}px`, height: `${hh}px` });
      main.style.display = liste[index].cliquer ? "block" : "none";
      main.style.left = `${x + w / 2 - 14}px`;
      main.style.top = `${y + hh - 6}px`;

      // Bulle : sous l'élément s'il y a la place, sinon au-dessus, sinon par-dessus.
      const bw = Math.min(380, lw - 24);
      const bh = bulle.offsetHeight || 200;
      let top = y + hh + 14;
      if (top + bh > lh - 8) top = y - bh - 14;
      if (top < 8) top = Math.max(8, lh - bh - 8);
      // Élément large et haut (page entière) : bulle en bas de l'écran.
      if (hh > lh * 0.6) top = lh - bh - 16;
      const left = Math.min(Math.max(12, x + w / 2 - bw / 2), lw - bw - 12);
      Object.assign(bulle.style, { width: `${bw}px`, left: `${left}px`, top: `${top}px`, transform: "none" });
    } else {
      projecteur.style.display = "none";
      main.style.display = "none";
      couvercle.style.display = "none";
      panneaux.forEach((p, i) => Object.assign(p.style, { left: "0", top: "0", width: "100%", height: i === 0 ? "100%" : "0" }));
      Object.assign(bulle.style, { width: `${Math.min(420, lw - 24)}px`, left: "50%", top: "50%", transform: "translate(-50%, -50%)" });
    }
    racine.classList.toggle("sans-cible", !cible);
    boucle = requestAnimationFrame(placer);
  };

  const afficher = async (i: number) => {
    const g = ++generation;
    detacherClic();
    index = i;
    const e = liste[i];
    if (e.route !== undefined && routeActuelle() !== e.route) allerA(e.route);
    cible = e.cibles ? await attendre(e.cibles) : null;
    if (g !== generation) return;
    if (e.cibles && !cible) {
      // Élément absent (droits, taille d'écran) : on passe à la suite.
      if (i < liste.length - 1) return void afficher(i + 1);
      cible = null;
    }
    cible?.scrollIntoView({ block: "center", behavior: "smooth" });

    const precedent = h("button", { class: "btn", type: "button", disabled: i === 0, on: { click: () => void afficher(i - 1) } }, t("tuto.precedent"));
    const dernier = i === liste.length - 1;
    const suivant = h(
      "button",
      { class: "btn btn-primaire", type: "button", on: { click: () => (dernier ? fermer(true) : void afficher(i + 1)) } },
      dernier ? t("tuto.terminer") : t("tuto.suivant"),
    );
    remplacer(
      bulle,
      h("div", { class: "tuto-progression" }, t("tuto.etape", { n: i + 1, total: liste.length })),
      h("h2", null, e.titre),
      h("p", null, e.texte),
      cible?.matches(".nav-plus") ? h("p", { class: "discret petit" }, t("tuto.dans_plus")) : null,
      e.cliquer ? h("p", { class: "tuto-consigne" }, "👆 ", t("tuto.cliquez")) : null,
      e.extra ? e.extra() : null,
      h(
        "div",
        { class: "tuto-boutons" },
        dernier ? null : h("button", { class: "btn btn-lien", type: "button", on: { click: () => fermer(true) } }, t("tuto.passer")),
        h("span", { class: "espace" }),
        precedent,
        e.cliquer ? null : suivant,
      ),
    );
    if (e.cliquer && cible) {
      surClic = () => {
        detacherClic();
        // Laisse la navigation se faire, puis étape suivante.
        setTimeout(() => void afficher(i + 1), 150);
      };
      cible.addEventListener("click", surClic, true);
    }
    bulle.focus({ preventScroll: true });
  };

  const surTouche = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      fermer(true);
    } else if ((e.key === "ArrowRight" || e.key === "Enter") && !liste[index].cliquer && e.target === bulle) {
      e.preventDefault();
      if (index < liste.length - 1) void afficher(index + 1);
      else fermer(true);
    } else if (e.key === "ArrowLeft" && index > 0 && e.target === bulle) {
      e.preventDefault();
      void afficher(index - 1);
    }
  };
  document.addEventListener("keydown", surTouche, true);

  placer();
  void afficher(0);
}

/** Lance le tutoriel si ce compte ne l'a jamais vu. */
export async function tutorielSiNouveau(): Promise<void> {
  try {
    const r = await api<{ vu: boolean }>("GET", "/moi/tutoriel");
    if (!r.vu) lancerTutoriel();
  } catch {
    /* serveur ancien ou hors ligne : pas de tutoriel */
  }
}

/** Ferme le tutoriel (déconnexion). */
export function fermerTutoriel(): void {
  actif?.fermer(false);
}
