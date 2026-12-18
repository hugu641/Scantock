// Point d'entrée de l'interface Scantock (navigateur et application Tauri).

import "./styles.css";
import {
  api,
  candidatsServeur,
  configurerServeur,
  configurerServeurs,
  definirJeton,
  empreinteConfiguree,
  ErreurApi,
  quandDeconnecte,
  quandServeurChange,
  urlServeur,
} from "./api";
import { h, icone, remplacer, toast } from "./dom";
import {
  bus,
  chargerReferentiels,
  chargerReglages,
  definirPrefixeStockage,
  etat,
  fermerSession,
  lireLocal,
  peut,
} from "./etat";
import { t } from "./i18n";
import { estTauri, natif } from "./plateforme";
import { arreterScans, ecouterScannerClavier } from "./scanner";
import { appliquerTheme } from "./theme";
import { allerA } from "./navigation";
import { arreterTempsReel, demarrerTempsReel, etatConnexion, type EtatConnexion } from "./temps-reel";
import { demarrerNotificationsApp } from "./notifications-app";
import { proposerInstallation } from "./installer-app";
import { proposerPush } from "./notifications-push";
import type { InfoConnexion, Statut, Utilisateur } from "./types";
import { pageConnexion } from "./pages/connexion";
import { pageDemarrage } from "./pages/demarrage";
import { pageAccueil } from "./pages/accueil";
import { pageScanner } from "./pages/scanner";
import { pageStock } from "./pages/stock";
import { pageManque } from "./pages/manque";
import { pageConseils } from "./pages/conseils";
import { pageProduit } from "./pages/produit";
import { pageHistorique } from "./pages/historique";
import { pageEtiquettes } from "./pages/etiquettes";
import { pageReglages } from "./pages/reglages";
import { pageUtilisateurs } from "./pages/utilisateurs";
import { pageTelecommande } from "./pages/telecommande";
import { pageImport } from "./pages/import";
import { pageLivraison } from "./pages/livraison";
import { fermerTutoriel, lancerTutoriel, tutorielSiNouveau } from "./tutoriel";
import { estNotreSession, marquerCodeDistant } from "./appairage";
import { bip } from "./scanner";

/** Une page reçoit son conteneur et ses paramètres ; elle renvoie éventuellement une fonction de nettoyage. */
export type Page = (conteneur: HTMLElement, params: Parametres) => void | (() => void);
export interface Parametres {
  chemin: string[];
  requete: URLSearchParams;
}

const racine = document.getElementById("app") as HTMLElement;

const PAGES: Record<string, { page: Page; titre: string }> = {
  "": { page: pageAccueil, titre: "nav.accueil" },
  scanner: { page: pageScanner, titre: "nav.scanner" },
  stock: { page: pageStock, titre: "nav.stock" },
  manque: { page: pageManque, titre: "nav.manque" },
  conseils: { page: pageConseils, titre: "nav.conseils" },
  produit: { page: pageProduit, titre: "nav.produit" },
  historique: { page: pageHistorique, titre: "nav.historique" },
  etiquettes: { page: pageEtiquettes, titre: "nav.etiquettes" },
  reglages: { page: pageReglages, titre: "nav.reglages" },
  utilisateurs: { page: pageUtilisateurs, titre: "nav.utilisateurs" },
  import: { page: pageImport, titre: "import.titre" },
  livraison: { page: pageLivraison, titre: "livraison.titre" },
};

let nettoyagePage: (() => void) | void;
let contenu: HTMLElement | null = null;
let detacherClavier: (() => void) | null = null;
let modeActuel: string | null = null;

/** Analyse le fragment d'URL courant. */
function routeCourante(): Parametres {
  const brut = window.location.hash.replace(/^#\/?/, "");
  const [chemin, req] = brut.split("?");
  return { chemin: (chemin ?? "").split("/").filter(Boolean).map(decodeURIComponent), requete: new URLSearchParams(req ?? "") };
}

/** Affiche la page correspondant à la route courante. */
function afficherRoute(): void {
  if (!contenu || !etat.utilisateur) return;
  arreterScans();
  if (typeof nettoyagePage === "function") nettoyagePage();
  const params = routeCourante();
  const entree = PAGES[params.chemin[0] ?? ""] ?? PAGES[""];
  document.title = `${t(entree.titre)} · Scantock`;
  remplacer(contenu);
  contenu.scrollTop = 0;
  window.scrollTo(0, 0);
  // Menu : met en évidence l'onglet actif.
  document.querySelectorAll<HTMLElement>("[data-route]").forEach((a) => {
    a.classList.toggle("actif", a.dataset.route === (params.chemin[0] ?? ""));
  });
  try {
    nettoyagePage = entree.page(contenu, params);
  } catch (e) {
    console.error(e);
    remplacer(contenu, h("p", { class: "erreur" }, String(e)));
  }
}

// --------------------------------------------------------------- Mise en page

function lienNav(route: string, nomIcone: string, libelle: string, classe = ""): HTMLAnchorElement {
  return h("a", { href: `#/${route}`, "data-route": route, class: `nav-lien ${classe}` }, icone(nomIcone), h("span", null, libelle));
}

function indicateurConnexion(): HTMLElement {
  const el = h("div", { class: "connexion-temps-reel", role: "status" });
  const maj = (e: EtatConnexion) => {
    el.dataset.etat = e;
    const libelle =
      e === "connecte"
        ? etat.clients > 1
          ? t("connexion.en_direct_n", { n: etat.clients })
          : t("connexion.en_direct")
        : e === "connexion"
          ? t("connexion.reconnexion")
          : t("connexion.hors_ligne");
    remplacer(el, h("span", { class: "point" }), h("span", { class: "libelle" }, libelle));
    el.title = libelle;
  };
  maj(etatConnexion());
  bus.on("connexion", (e) => maj(e as EtatConnexion));
  bus.on("ws:clients", () => maj(etatConnexion()));
  return el;
}

function menuPlus(): HTMLElement {
  const panneau = h("div", { class: "menu-plus", hidden: true });
  const fermer = () => (panneau.hidden = true);
  remplacer(
    panneau,
    lienNav("conseils", "idee", t("nav.conseils")),
    lienNav("etiquettes", "etiquette", t("nav.etiquettes")),
    peut("utilisateur") ? lienNav("livraison", "livraison", t("nav.livraison")) : null,
    peut("admin") ? lienNav("utilisateurs", "utilisateurs", t("nav.utilisateurs")) : null,
    lienNav("reglages", "reglages", t("nav.reglages")),
    h(
      "button",
      { class: "nav-lien", on: { click: () => { fermer(); void deconnecter(); } } },
      icone("sortie"),
      h("span", null, t("nav.deconnexion")),
    ),
  );
  panneau.addEventListener("click", (e) => {
    if ((e.target as HTMLElement).closest("a")) fermer();
  });
  const bouton = h(
    "button",
    {
      class: "nav-lien nav-plus",
      "aria-label": t("nav.plus"),
      on: {
        click: (e) => {
          e.stopPropagation();
          panneau.hidden = !panneau.hidden;
        },
      },
    },
    icone("menu"),
    h("span", null, t("nav.plus")),
  );
  document.addEventListener("click", (e) => {
    if (!panneau.contains(e.target as Node)) fermer();
  });
  return h("div", { class: "nav-plus-conteneur" }, bouton, panneau);
}

function entete(): HTMLElement {
  const titre = h("div", { class: "marque" });
  const majTitre = () => {
    const logo = etat.reglages.logo;
    remplacer(
      titre,
      logo ? h("img", { src: logo, alt: "", class: "logo" }) : h("span", { class: "logo-defaut" }, icone("stock")),
      h("span", { class: "nom" }, etat.reglages.nom_entreprise || "Scantock"),
    );
  };
  majTitre();
  bus.on("reglages", majTitre);
  return h(
    "header",
    { class: "entete" },
    h("a", { href: "#/", class: "marque-lien" }, titre),
    indicateurConnexion(),
    h(
      "button",
      { class: "btn btn-petit bouton-tuto", type: "button", "data-tuto": "bouton-tuto", title: t("tuto.bouton_titre"), on: { click: () => lancerTutoriel() } },
      icone("aide"),
      h("span", null, t("tuto.bouton")),
    ),
    h("span", { class: "utilisateur-courant", title: etat.utilisateur?.role ?? "" }, etat.utilisateur?.nom ?? ""),
  );
}

function navigation(): HTMLElement {
  return h(
    "nav",
    { class: "navigation", "aria-label": t("nav.principale") },
    lienNav("", "accueil", t("nav.accueil")),
    lienNav("stock", "stock", t("nav.stock")),
    lienNav("manque", "alerte", t("nav.manque")),
    lienNav("conseils", "idee", t("nav.conseils"), "nav-large"),
    lienNav("scanner", "scanner", t("nav.scanner"), "nav-scanner"),
    lienNav("historique", "historique", t("nav.historique")),
    // Liens supplémentaires visibles dans la barre latérale (grand écran).
    h(
      "div",
      { class: "nav-secondaire" },
      lienNav("etiquettes", "etiquette", t("nav.etiquettes")),
      peut("utilisateur") ? lienNav("livraison", "livraison", t("nav.livraison")) : null,
      peut("admin") ? lienNav("utilisateurs", "utilisateurs", t("nav.utilisateurs")) : null,
      lienNav("reglages", "reglages", t("nav.reglages")),
      h("button", { class: "nav-lien", on: { click: () => void deconnecter() } }, icone("sortie"), h("span", null, t("nav.deconnexion"))),
    ),
    menuPlus(),
  );
}

/** Construit l'application une fois connecté. */
async function lancerApplication(): Promise<void> {
  await Promise.all([chargerReglages(), chargerReferentiels()]);
  contenu = h("main", { class: "contenu", id: "contenu", tabindex: "-1" });
  remplacer(racine, h("div", { class: "application" }, entete(), navigation(), contenu));
  await demarrerTempsReel();
  // Notifications natives (rupture de stock) et vérification de mise à jour de l'app.
  demarrerNotificationsApp();
  // Mémorise toutes les adresses du serveur pour la connexion automatique.
  void enrichirServeur();

  // Scanner USB : un code scanné n'importe où ouvre la page Scanner.
  detacherClavier?.();
  detacherClavier = ecouterScannerClavier((code) => recevoirCode(code));
  afficherRoute();
  // Nouveau compte : visite guidée automatique.
  // Puis, sur le navigateur d'un téléphone, propose d'ajouter le raccourci à l'écran
  // d'accueil (après la visite guidée éventuelle, pour ne pas les superposer).
  void tutorielSiNouveau().then(() => {
    proposerInstallation();
    void proposerPush();
  });
}

// --------------------------------------------------------------- Événements

/** Code reçu d'un scanner USB ou d'un téléphone appairé : traité par la page Scanner. */
/**
 * `ficheSeulement` : le code vient du téléphone, qui choisit lui-même l'action
 * (ajouter, retirer) ; le PC affiche la fiche sans appliquer son action.
 */
function recevoirCode(code: string, ficheSeulement = false): void {
  if (routeCourante().chemin[0] === "scanner") bus.emit("scan:code", { code, ficheSeulement });
  else allerA(`scanner?code=${encodeURIComponent(code)}${ficheSeulement ? "&fiche=1" : ""}`);
}

// Téléphone utilisé comme douchette : le code arrive par le temps réel.
bus.on("ws:scan_distant", (d) => {
  const { session, code, appliquer } = d as { session: string; code: string; appliquer?: boolean };
  if (!estNotreSession(session) || !etat.utilisateur) return;
  bip(true);
  marquerCodeDistant(code);
  recevoirCode(code, appliquer === false);
});

window.addEventListener("hashchange", afficherRoute);
bus.on("ws:reglages", () => void chargerReglages().catch(() => undefined));
bus.on("ws:referentiels", () => void chargerReferentiels().catch(() => undefined));
bus.on("ws:recharger", () => {
  void Promise.all([chargerReglages(), chargerReferentiels()]).catch(() => undefined);
});
bus.on("ws:utilisateurs", async () => {
  // Rôle modifié ou compte supprimé : on revérifie la session.
  try {
    const u = await api<Utilisateur>("GET", "/moi");
    if (etat.utilisateur && u.role !== etat.utilisateur.role) {
      etat.utilisateur = u;
      await lancerApplication();
    }
  } catch {
    /* géré par quandDeconnecte */
  }
});

quandDeconnecte(() => {
  arreterTempsReel();
  fermerSession();
  toast(t("connexion.session_expiree"), "erreur");
  void afficherConnexion();
});

/** Déconnexion volontaire. */
export async function deconnecter(): Promise<void> {
  fermerTutoriel();
  try {
    await api("POST", "/deconnexion");
  } catch {
    /* hors ligne : on se déconnecte localement */
  }
  arreterTempsReel();
  detacherClavier?.();
  fermerSession();
  await afficherConnexion();
}

/** Écran de connexion (ou d'installation au premier lancement). */
async function afficherConnexion(): Promise<void> {
  const statut = await api<Statut>("GET", "/statut");
  etat.statut = statut;
  pageConnexion(racine, statut, async () => {
    await lancerApplication();
  });
}

/** Écran « serveur injoignable ». */
function afficherInjoignable(detail: string): void {
  remplacer(
    racine,
    h(
      "div",
      { class: "ecran-centre" },
      h(
        "div",
        { class: "carte carte-etroite" },
        h("h1", null, t("demarrage.injoignable")),
        h("p", null, t("demarrage.injoignable_detail", { url: urlServeur() })),
        h("p", { class: "discret" }, detail),
        h(
          "div",
          { class: "actions" },
          estTauri
            ? h(
                "button",
                {
                  class: "btn",
                  on: {
                    click: async () => {
                      await natif.ecrireConfig({ mode: null, url: null, empreinte: null });
                      window.location.reload();
                    },
                  },
                },
                t("demarrage.changer_serveur"),
              )
            : null,
          h("button", { class: "btn btn-primaire", on: { click: () => window.location.reload() } }, t("commun.reessayer")),
        ),
      ),
    ),
  );
}

/** Prépare la connexion au serveur selon la plateforme. */
async function preparerServeur(): Promise<boolean> {
  if (!estTauri) {
    // Navigateur : l'API est sur la même origine. On retire l'empreinte éventuelle du QR.
    if (window.location.hash.includes("scantock-fp=")) history.replaceState(null, "", window.location.pathname);
    return true;
  }
  const config = await natif.lireConfig();
  if (!config.mode) {
    pageDemarrage(racine, () => void demarrer());
    return false;
  }
  modeActuel = config.mode;
  if (config.mode === "serveur") {
    const info = await natif.demarrerServeur();
    configurerServeur(`http://127.0.0.1:${info.port_http}`);
    definirPrefixeStockage("local");
  } else {
    // Mode client : toutes les adresses connues (locale, publique…). L'appli
    // essaie chacune et garde celle qui répond, et persiste ce choix.
    const urls = config.urls && config.urls.length ? config.urls : config.url ? [config.url] : [];
    configurerServeurs(urls, config.empreinte);
    // Préfixe de stockage STABLE par serveur (empreinte du certificat), pour que
    // la session reste valable quelle que soit l'adresse utilisée (maison/distance).
    definirPrefixeStockage(config.empreinte ?? config.url ?? "client");
    quandServeurChange((liste) => {
      void natif.ecrireConfig({ mode: "client", url: liste[0] ?? null, urls: liste, empreinte: empreinteConfiguree() });
    });
  }
  return true;
}

/**
 * Après connexion, demande au serveur toutes ses adresses (locales + publiques)
 * et les mémorise comme candidates : la prochaine ouverture se connectera
 * automatiquement, à la maison comme à distance.
 */
async function enrichirServeur(): Promise<void> {
  if (!estTauri || modeActuel !== "client") return;
  try {
    const info = await api<InfoConnexion>("GET", "/connexion-info");
    const connues = [urlServeur(), ...candidatsServeur(), ...info.adresses.map((a) => a.url), ...(info.adresses_locales ?? [])];
    configurerServeurs(connues, empreinteConfiguree());
    const liste = candidatsServeur();
    await natif.ecrireConfig({ mode: "client", url: liste[0] ?? null, urls: liste, empreinte: empreinteConfiguree() });
  } catch {
    /* enrichissement best-effort : sans effet si le serveur ne répond pas */
  }
}

/** Démarrage de l'interface. */
async function demarrer(): Promise<void> {
  appliquerTheme();
  // Téléphone qui a scanné le QR « scanner avec mon téléphone » du PC : page dédiée, sans connexion.
  const telecommande = /^#\/telecommande\/([0-9a-f]{16,128})(?:\/categorie\/(\d+))?$/i.exec(window.location.hash);
  if (telecommande && !estTauri) {
    pageTelecommande(racine, telecommande[1], telecommande[2] ? Number(telecommande[2]) : undefined);
    return;
  }
  try {
    if (!(await preparerServeur())) return;
    const jeton = lireLocal("jeton");
    if (jeton) {
      definirJeton(jeton);
      try {
        etat.utilisateur = await api<Utilisateur>("GET", "/moi");
        etat.statut = await api<Statut>("GET", "/statut");
        await lancerApplication();
        return;
      } catch (e) {
        if (e instanceof ErreurApi && e.statut === 0) throw e;
        fermerSession();
      }
    }
    await afficherConnexion();
  } catch (e) {
    afficherInjoignable(e instanceof Error ? e.message : String(e));
  }
}

void demarrer();
