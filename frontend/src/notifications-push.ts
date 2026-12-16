// Notifications d'alerte de stock sur cet appareil (Web Push) : elles arrivent même
// quand Scantock est fermé. Nécessite une connexion HTTPS de confiance (le navigateur
// refuse les « service workers » avec un certificat non approuvé) ; sur iPhone,
// l'application doit d'abord être ajoutée à l'écran d'accueil (iOS 16.4 ou plus).

import { api } from "./api";
import { h, icone } from "./dom";
import { ecrireLocal, lireLocal } from "./etat";
import { t } from "./i18n";
import { estTauri } from "./plateforme";

const CLE_MASQUE = "push:masque";
const DELAI_REDEMANDE_MS = 14 * 24 * 3600 * 1000;

export type EtatPush = "indisponible" | "refuse" | "inactif" | "actif";

/** Le navigateur sait-il recevoir des notifications push dans ce contexte ? */
export function pushPossible(): boolean {
  return !estTauri && window.isSecureContext && "serviceWorker" in navigator && "PushManager" in window && "Notification" in window;
}

function cleEnOctets(base64url: string): Uint8Array {
  const base64 = (base64url + "=".repeat((4 - (base64url.length % 4)) % 4)).replace(/-/g, "+").replace(/_/g, "/");
  const brut = atob(base64);
  return Uint8Array.from(brut, (c) => c.charCodeAt(0));
}

async function enregistrement(): Promise<ServiceWorkerRegistration> {
  const reg = await navigator.serviceWorker.register("./sw.js");
  await navigator.serviceWorker.ready;
  return reg;
}

/** État actuel sur cet appareil. */
export async function etatPush(): Promise<EtatPush> {
  if (!pushPossible()) return "indisponible";
  if (Notification.permission === "denied") return "refuse";
  try {
    const reg = await navigator.serviceWorker.getRegistration();
    const abo = await reg?.pushManager.getSubscription();
    return abo && Notification.permission === "granted" ? "actif" : "inactif";
  } catch {
    return "indisponible";
  }
}

/** Demande l'autorisation, s'abonne et enregistre l'appareil sur le serveur. */
export async function activerPush(): Promise<void> {
  if (!pushPossible()) throw new Error(t("push.indisponible"));
  const permission = Notification.permission === "granted" ? "granted" : await Notification.requestPermission();
  if (permission !== "granted") throw new Error(t("push.refuse"));
  const reg = await enregistrement();
  const { cle } = await api<{ cle: string }>("GET", "/push/cle");
  let abo = await reg.pushManager.getSubscription();
  if (!abo) {
    abo = await reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: cleEnOctets(cle) as BufferSource });
  }
  await api("POST", "/push/abonnement", abo.toJSON());
}

/** Retire l'abonnement de cet appareil. */
export async function desactiverPush(): Promise<void> {
  const reg = await navigator.serviceWorker.getRegistration();
  const abo = await reg?.pushManager.getSubscription();
  if (!abo) return;
  await api("DELETE", "/push/abonnement", { endpoint: abo.endpoint }).catch(() => undefined);
  await abo.unsubscribe();
}

/** Envoie une notification de test à cet utilisateur. */
export async function testerPush(): Promise<void> {
  await api("POST", "/push/test");
}

/**
 * À appeler après la connexion : si l'autorisation est déjà donnée, rattache
 * l'appareil au compte en silence ; sinon propose d'activer les alertes.
 */
export async function proposerPush(): Promise<void> {
  if (!pushPossible()) return;
  try {
    if (Notification.permission === "granted") {
      await activerPush();
      return;
    }
  } catch {
    return;
  }
  if (Notification.permission !== "default") return;
  const v = Number(lireLocal(CLE_MASQUE));
  if (Number.isFinite(v) && v > 0 && Date.now() - v < DELAI_REDEMANDE_MS) return;
  if (document.querySelector(".invite-push")) return;
  // On laisse d'abord passer la visite guidée et l'invitation d'installation.
  if (document.querySelector(".tuto, .invite-installation")) {
    window.setTimeout(() => void proposerPush(), 8000);
    return;
  }
  const fermer = () => {
    ecrireLocal(CLE_MASQUE, String(Date.now()));
    bandeau.remove();
  };
  const activer = h("button", { class: "btn btn-primaire btn-petit", type: "button" }, t("push.activer"));
  activer.addEventListener("click", async () => {
    activer.setAttribute("disabled", "");
    try {
      await activerPush();
      bandeau.remove();
    } catch {
      fermer();
    }
  });
  const bandeau = h(
    "div",
    { class: "invite-installation invite-push", role: "region", "aria-label": t("push.titre") },
    h("img", { src: "./icons/apple-touch-icon.png", alt: "", class: "invite-icone" }),
    h("div", { class: "invite-texte" }, h("strong", null, t("push.titre")), h("span", { class: "discret petit" }, t("push.accroche"))),
    h("div", { class: "invite-actions" }, activer),
    h("button", { class: "btn-icone invite-fermer", type: "button", "aria-label": t("installer.plus_tard"), on: { click: fermer } }, icone("fermer")),
  );
  document.body.append(bandeau);
}
