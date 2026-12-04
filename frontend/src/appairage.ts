// Scan à distance : un téléphone sert de douchette sans fil pour ce PC.
//
// Le PC demande un lien d'appairage au serveur et l'affiche en QR code. Le téléphone
// l'ouvre (appareil photo → navigateur), scanne les articles, et chaque code arrive
// ici en temps réel par le WebSocket (événement `scan_distant`).

import { api, ErreurApi, requete, urlImage } from "./api";
import { fenetre, h, icone, remplacer, toast } from "./dom";
import { bus } from "./etat";
import { t } from "./i18n";
import { estAndroid } from "./plateforme";

interface Appairage {
  jeton: string;
  session: string;
  urls: string[];
  telephoneConnecte: boolean;
}

let courant: Appairage | null = null;

/** Vrai sur un ordinateur (pas de téléphone ni de tablette tactile). */
export function estOrdinateur(): boolean {
  if (estAndroid || /iphone|ipad|ipod/i.test(navigator.userAgent)) return false;
  return !window.matchMedia("(pointer: coarse)").matches;
}

/** Appairage en cours, s'il existe. */
export function appairageActif(): Appairage | null {
  return courant;
}

/** Vrai si un événement venu du serveur concerne notre appairage. */
export function estNotreSession(session: unknown): boolean {
  return !!courant && courant.session === session;
}

/** Démarre (ou réutilise) un appairage. */
async function demarrer(): Promise<Appairage> {
  if (courant) return courant;
  const r = await api<{ jeton: string; session: string; urls: string[] }>("POST", "/scan-distant");
  // Si le serveur ne connaît pas son adresse réseau, on reprend celle de la page.
  const urls = r.urls.length ? r.urls : [`${window.location.origin}/#/telecommande/${r.jeton}`];
  courant = { ...r, urls, telephoneConnecte: false };
  bus.emit("appairage");
  return courant;
}

/** Met fin à l'appairage. */
export async function arreterAppairage(): Promise<void> {
  const a = courant;
  courant = null;
  bus.emit("appairage");
  if (a) await api("DELETE", `/scan-distant/${a.jeton}`).catch(() => undefined);
}

/** Affiche le QR code à scanner avec le téléphone. */
export async function ouvrirAppairage(): Promise<void> {
  const a = await demarrer();
  const etatTel = h("p", { class: "statut-appairage" });
  const majEtat = () => {
    remplacer(
      etatTel,
      courant?.telephoneConnecte
        ? [h("span", { class: "point ok" }), t("appairage.connecte")]
        : [h("span", { class: "spinner" }), t("appairage.attente")],
    );
  };
  majEtat();
  const img = h("img", { class: "qr qr-appairage", alt: t("appairage.qr") });
  // On privilégie l'adresse HTTPS : la caméra du navigateur mobile l'exige.
  const url = a.urls.find((u) => u.startsWith("https://")) ?? a.urls[0];
  urlImage(`/qr.svg${requete({ texte: url, taille: 320 })}`).then((u) => (img.src = u)).catch(() => undefined);

  const f = fenetre(
    t("appairage.titre"),
    h(
      "div",
      { class: "appairage" },
      h("ol", { class: "etapes" }, h("li", null, t("appairage.etape1")), h("li", null, t("appairage.etape2")), h("li", null, t("appairage.etape3"))),
      h("div", { class: "qr-cadre" }, img),
      // Adresse interne à Docker (172.16 à 172.31) : injoignable depuis le téléphone.
      /^https?:\/\/172\.(1[6-9]|2\d|3[01])\./.test(url) ? h("p", { class: "avertissement petit" }, t("appairage.adresse_docker")) : null,
      etatTel,
      h("details", null, h("summary", null, t("appairage.lien")), h("code", { class: "url-connexion petit" }, url)),
      h("p", { class: "discret petit" }, t("appairage.aide_https")),
      h(
        "div",
        { class: "actions" },
        h("button", { class: "btn", on: { click: () => { void arreterAppairage(); f.fermer(); } } }, icone("fermer"), t("appairage.arreter")),
        h("button", { class: "btn btn-primaire", on: { click: () => f.fermer() } }, t("appairage.continuer")),
      ),
    ),
  );
  const fin = bus.on("ws:telephone_connecte", (d) => {
    if (!estNotreSession((d as { session: string }).session)) return;
    majEtat();
    // Le téléphone est prêt : on referme la fenêtre pour laisser place aux scans.
    setTimeout(() => {
      fin();
      if (f.corps.isConnected) f.fermer();
    }, 1200);
  });
}

// Le téléphone a ouvert le lien.
bus.on("ws:telephone_connecte", (d) => {
  if (!courant || !estNotreSession((d as { session: string }).session)) return;
  if (!courant.telephoneConnecte) toast(t("appairage.connecte"), "succes");
  courant.telephoneConnecte = true;
  bus.emit("appairage");
});

// ------------------------------------------------ Création d'un article inconnu

/** Codes reçus du téléphone (pour proposer la création « ici ou sur le téléphone »). */
const codesDistants = new Set<string>();

/** Mémorise qu'un code vient du téléphone appairé. */
export function marquerCodeDistant(code: string): void {
  codesDistants.add(code);
  if (codesDistants.size > 200) codesDistants.delete(codesDistants.values().next().value as string);
}

/** Vrai si ce code a été scanné par le téléphone appairé (toujours relié). */
export function estCodeDistant(code: string): boolean {
  return !!courant && codesDistants.has(code);
}

/**
 * Réserve la création de l'article sur le PC. Renvoie `false` (avec un message)
 * si le téléphone a déjà commencé à le créer.
 */
export async function reserverCreationPC(code: string): Promise<boolean> {
  if (!courant) return true;
  try {
    await api("POST", `/scan-distant/${courant.jeton}/creation`, { code, ou: "pc" });
    return true;
  } catch (e) {
    if (e instanceof ErreurApi && e.statut === 409) {
      toast(e.message, "info");
      return false;
    }
    throw e;
  }
}

/** Abandonne la création sur le PC (le téléphone pourra la faire). */
export function libererCreation(code: string): void {
  if (courant) void api("DELETE", `/scan-distant/${courant.jeton}/creation${requete({ code })}`).catch(() => undefined);
}
