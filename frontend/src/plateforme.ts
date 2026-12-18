// Détection de la plateforme (navigateur ou application Tauri) et accès aux
// commandes natives de l'application.

import type { InfoConnexion } from "./types";

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

/** Vrai dans l'application Tauri (Windows, Linux, Android). */
export const estTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** Vrai sur Android (application ou navigateur). */
export const estAndroid = /android/i.test(navigator.userAgent);

/** Vrai sur un appareil mobile (Android dans l'application Tauri). */
export const estMobileTauri = estTauri && estAndroid;

/** Configuration persistante de l'application Tauri. */
export interface ConfigApp {
  /** `null` au premier lancement. */
  mode: "serveur" | "client" | null;
  /** URL du serveur (mode client) : adresse principale / dernière qui a répondu. */
  url: string | null;
  /**
   * Adresses candidates du serveur (locale, publique…). L'application essaie
   * chacune et utilise automatiquement celle qui répond. Omis = déduit de `url`.
   */
  urls?: string[];
  /** Empreinte SHA-256 du certificat épinglé (mode client HTTPS). */
  empreinte: string | null;
}

/** Serveur découvert sur le réseau local (mDNS). */
export interface ServeurDecouvert {
  nom: string;
  hote: string;
  adresses: string[];
  port_http: number;
  port_https: number | null;
  empreinte: string | null;
}

/** Réponse d'une requête relayée par la partie native de l'application. */
export interface ReponseNative {
  statut: number;
  type_contenu: string;
  corps: string; // base64
}

async function invoquer<T>(commande: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(commande, args);
}

/** Commandes natives de l'application Tauri. */
export const natif = {
  lireConfig: () => invoquer<ConfigApp>("lire_config"),
  ecrireConfig: (config: ConfigApp) => invoquer<void>("ecrire_config", { config }),
  demarrerServeur: () => invoquer<InfoConnexion>("demarrer_serveur"),
  arreterServeur: () => invoquer<void>("arreter_serveur"),
  infoServeurLocal: () => invoquer<InfoConnexion | null>("info_serveur_local"),
  decouvrir: (dureeMs = 3000) => invoquer<ServeurDecouvert[]>("decouvrir_serveurs", { dureeMs }),
  sonder: (url: string) => invoquer<{ empreinte: string | null; statut: unknown }>("sonder_serveur", { url }),
  requete: (args: { methode: string; url: string; entetes: [string, string][]; corps: string | null; empreinte: string | null }) =>
    invoquer<ReponseNative>("requete_native", args),
  wsConnecter: (url: string, empreinte: string | null) => invoquer<void>("ws_connecter", { url, empreinte }),
  wsEnvoyer: (texte: string) => invoquer<void>("ws_envoyer", { texte }),
  wsFermer: () => invoquer<void>("ws_fermer"),
  afficherAlerte: (donnees: string, hauteur: number) => invoquer<void>("afficher_alerte", { donnees, hauteur }),
  majPastille: (nombre: number, ruptures: number) => invoquer<void>("maj_pastille", { nombre, ruptures }),
  demarrageAuto: () => invoquer<boolean>("plugin:autostart|is_enabled"),
  definirDemarrageAuto: (actif: boolean) => invoquer<void>(actif ? "plugin:autostart|enable" : "plugin:autostart|disable"),
  majAutoPossible: () => invoquer<boolean>("mise_a_jour_auto_possible"),
  installerMiseAJour: (url: string) => invoquer<void>("installer_mise_a_jour", { url }),
  /** Enregistre un fichier (base64) dans Téléchargements ; renvoie son chemin complet. */
  enregistrerTelechargement: (nom: string, contenu: string) => invoquer<string>("enregistrer_telechargement", { nom, contenu }),
  ouvrirFichier: (chemin: string, dansDossier: boolean) => invoquer<void>("ouvrir_fichier", { chemin, dansDossier }),
};

/** Écoute un événement émis par la partie Rust de l'application. */
export async function ecouterNatif<T>(evenement: string, fn: (charge: T) => void): Promise<() => void> {
  const { listen } = await import("@tauri-apps/api/event");
  return listen<T>(evenement, (e) => fn(e.payload));
}

/**
 * Demande (une fois) la permission d'envoyer des notifications. À appeler au
 * démarrage : sur Android 13+ la permission doit être accordée AVANT la première
 * notification, sinon elle est silencieusement ignorée. Renvoie `true` si accordée.
 */
export async function preparerNotifications(): Promise<boolean> {
  if (!estTauri) return false;
  try {
    const n = await import("@tauri-apps/plugin-notification");
    let accordee = await n.isPermissionGranted();
    if (!accordee) accordee = (await n.requestPermission()) === "granted";
    return accordee;
  } catch {
    return false;
  }
}

/**
 * Envoie une notification native du système (rupture de stock…). Demande la
 * permission au besoin. Sans effet hors de l'application Tauri ou si refusée.
 * Renvoie `true` si la notification a pu être envoyée.
 */
export async function notifier(titre: string, corps: string): Promise<boolean> {
  if (!estTauri) return false;
  try {
    const n = await import("@tauri-apps/plugin-notification");
    let accordee = await n.isPermissionGranted();
    if (!accordee) accordee = (await n.requestPermission()) === "granted";
    if (!accordee) return false;
    n.sendNotification({ title: titre, body: corps });
    return true;
  } catch {
    /* notifications indisponibles sur cette plateforme */
    return false;
  }
}

/** Version de l'application native (ex : « 0.1.0 »), ou `null` hors Tauri. */
export async function versionApp(): Promise<string | null> {
  if (!estTauri) return null;
  try {
    const { getVersion } = await import("@tauri-apps/api/app");
    return await getVersion();
  } catch {
    return null;
  }
}

/** Ouvre une URL dans le navigateur du système (téléchargements depuis l'application). */
export async function ouvrirExterne(url: string): Promise<void> {
  if (estTauri) {
    const { openUrl } = await import("@tauri-apps/plugin-opener");
    await openUrl(url);
  } else {
    window.open(url, "_blank", "noopener");
  }
}

/** Scan natif via la caméra (Android). Renvoie `null` si annulé. */
export async function scanNatif(): Promise<string | null> {
  const scanner = await import("@tauri-apps/plugin-barcode-scanner");
  let permission = await scanner.checkPermissions();
  if (permission !== "granted") permission = await scanner.requestPermissions();
  if (permission !== "granted") throw new Error("Permission caméra refusée");
  const F = scanner.Format;
  const resultat = await scanner.scan({
    windowed: false,
    formats: [
      F.QRCode,
      F.EAN13,
      F.EAN8,
      F.UPC_A,
      F.UPC_E,
      F.Code128,
      F.Code39,
      F.Code93,
      F.Codabar,
      F.ITF,
      F.DataMatrix,
      F.Aztec,
      F.PDF417,
    ],
  });
  return resultat?.content ?? null;
}

/** Annule un scan natif en cours. */
export async function annulerScanNatif(): Promise<void> {
  try {
    const scanner = await import("@tauri-apps/plugin-barcode-scanner");
    await scanner.cancel();
  } catch {
    /* rien à annuler */
  }
}
