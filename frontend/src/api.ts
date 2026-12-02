// Client de l'API Scantock.
//
// Deux transports :
// - `fetch` classique dans le navigateur (interface servie par le serveur) ;
// - dans l'application Tauri, requêtes relayées par la partie Rust : pas de souci de
//   CORS ni de contenu mixte, et en HTTPS auto-signé le certificat est vérifié par
//   épinglage de son empreinte (lue dans le QR de connexion).

import { estTauri, natif } from "./plateforme";
import { t } from "./i18n";

/** Erreur renvoyée par l'API (message en français). */
export class ErreurApi extends Error {
  constructor(
    message: string,
    public statut: number,
    public code: string,
  ) {
    super(message);
  }
}

let base = "";
let empreinte: string | null = null;
let jeton: string | null = null;
let surDeconnexion: (() => void) | null = null;

/** Configure le serveur cible (vide = même origine que la page). */
export function configurerServeur(url: string, fp: string | null = null): void {
  base = url.replace(/\/+$/, "");
  empreinte = fp && base.startsWith("https://") ? fp : null;
}

/** URL de base du serveur (vide si même origine). */
export function urlServeur(): string {
  return base || window.location.origin;
}

/** Vrai si les requêtes passent par la partie native (application Tauri). */
export function transportNatif(): boolean {
  return estTauri && base !== "";
}

/** Empreinte épinglée. */
export function empreinteEpinglee(): string | null {
  return empreinte;
}

export function definirJeton(j: string | null): void {
  jeton = j;
}

export function jetonCourant(): string | null {
  return jeton;
}

/** Fonction appelée quand le serveur refuse la session (expirée). */
export function quandDeconnecte(fn: () => void): void {
  surDeconnexion = fn;
}

function base64VersOctets(b64: string): Uint8Array {
  const bin = atob(b64);
  const o = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) o[i] = bin.charCodeAt(i);
  return o;
}

async function octetsVersBase64(donnees: Blob | ArrayBuffer | Uint8Array | string): Promise<string> {
  const blob = donnees instanceof Blob ? donnees : new Blob([donnees as BlobPart]);
  const tampon = new Uint8Array(await blob.arrayBuffer());
  let bin = "";
  const tranche = 0x8000;
  for (let i = 0; i < tampon.length; i += tranche) {
    bin += String.fromCharCode(...tampon.subarray(i, i + tranche));
  }
  return btoa(bin);
}

interface ReponseBrute {
  statut: number;
  typeContenu: string;
  blob: () => Promise<Blob>;
  texte: () => Promise<string>;
}

/** Envoie une requête HTTP brute via le transport adapté. */
async function envoyer(
  methode: string,
  chemin: string,
  corps?: Blob | ArrayBuffer | Uint8Array | string,
  typeContenu?: string,
): Promise<ReponseBrute> {
  const url = `${base}/api/v1${chemin}`;
  const entetes: [string, string][] = [];
  if (jeton) entetes.push(["Authorization", `Bearer ${jeton}`]);
  if (typeContenu) entetes.push(["Content-Type", typeContenu]);

  if (transportNatif()) {
    const r = await natif.requete({
      methode,
      url,
      entetes,
      corps: corps === undefined ? null : await octetsVersBase64(corps),
      empreinte,
    });
    const octets = base64VersOctets(r.corps);
    const blob = new Blob([octets as BlobPart], { type: r.type_contenu });
    return {
      statut: r.statut,
      typeContenu: r.type_contenu,
      blob: async () => blob,
      texte: async () => new TextDecoder().decode(octets),
    };
  }

  let rep: Response;
  try {
    rep = await fetch(url, {
      method: methode,
      headers: Object.fromEntries(entetes),
      body: corps as BodyInit | undefined,
    });
  } catch {
    throw new ErreurApi(t("erreur.reseau"), 0, "reseau");
  }
  return {
    statut: rep.status,
    typeContenu: rep.headers.get("content-type") ?? "",
    blob: () => rep.blob(),
    texte: () => rep.text(),
  };
}

/** Lit la réponse : JSON si possible, erreur `ErreurApi` sinon. */
async function lire<T>(r: ReponseBrute): Promise<T> {
  if (r.statut === 204) return undefined as T;
  const texte = await r.texte();
  let donnees: unknown = null;
  try {
    donnees = texte ? JSON.parse(texte) : null;
  } catch {
    donnees = null;
  }
  if (r.statut >= 200 && r.statut < 300) return donnees as T;
  const obj = (donnees ?? {}) as { erreur?: string; code?: string };
  const err = new ErreurApi(obj.erreur ?? t("erreur.serveur", { statut: r.statut }), r.statut, obj.code ?? "inconnu");
  if (r.statut === 401 && err.code === "non_authentifie" && jeton) {
    surDeconnexion?.();
  }
  throw err;
}

/** Appel JSON de l'API. */
export async function api<T>(methode: string, chemin: string, corps?: unknown): Promise<T> {
  const r = await envoyer(
    methode,
    chemin,
    corps === undefined ? undefined : JSON.stringify(corps),
    corps === undefined ? undefined : "application/json",
  );
  return lire<T>(r);
}

/** Envoi d'un fichier brut (photo, CSV, sauvegarde). */
export async function apiFichier<T>(methode: string, chemin: string, fichier: Blob, typeContenu: string): Promise<T> {
  const r = await envoyer(methode, chemin, fichier, typeContenu);
  return lire<T>(r);
}

/** Construit une chaîne de requête à partir d'un objet (valeurs vides ignorées). */
export function requete(params: Record<string, string | number | boolean | null | undefined>): string {
  const p = new URLSearchParams();
  for (const [k, v] of Object.entries(params)) {
    if (v !== null && v !== undefined && v !== "" && v !== false) p.set(k, String(v));
  }
  const s = p.toString();
  return s ? `?${s}` : "";
}

/** URL complète d'une ressource de l'API, avec le jeton en paramètre (liens, images). */
export function urlApi(chemin: string, avecJeton = false): string {
  const sep = chemin.includes("?") ? "&" : "?";
  return `${base}/api/v1${chemin}${avecJeton && jeton ? `${sep}jeton=${jeton}` : ""}`;
}

const cacheImages = new Map<string, string>();

/**
 * URL utilisable dans `<img src>`. En mode épinglé, l'image est téléchargée via
 * la partie native puis exposée en `blob:` (le navigateur intégré refuserait le certificat).
 */
export async function urlImage(chemin: string, avecJeton = false): Promise<string> {
  if (!transportNatif()) return urlApi(chemin, avecJeton);
  const existant = cacheImages.get(chemin);
  if (existant) return existant;
  const r = await envoyer("GET", chemin);
  if (r.statut !== 200) throw new ErreurApi(t("erreur.image"), r.statut, "image");
  const url = URL.createObjectURL(await r.blob());
  cacheImages.set(chemin, url);
  return url;
}

/** Remplit un `<img>` de façon asynchrone. */
export function chargerImage(img: HTMLImageElement, chemin: string, avecJeton = false): HTMLImageElement {
  urlImage(chemin, avecJeton)
    .then((u) => {
      img.src = u;
    })
    .catch(() => img.classList.add("image-erreur"));
  return img;
}

/** Télécharge un fichier de l'API (export, sauvegarde) sous forme de Blob. */
export async function telechargerBlob(chemin: string): Promise<Blob> {
  const r = await envoyer("GET", chemin);
  if (r.statut !== 200) await lire(r);
  return r.blob();
}

/** URL du WebSocket temps réel. */
export function urlWebSocket(): string {
  const origine = base || window.location.origin;
  return `${origine.replace(/^http/, "ws")}/api/v1/ws?jeton=${jeton ?? ""}`;
}
