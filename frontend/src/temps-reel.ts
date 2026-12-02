// Connexion temps réel (WebSocket) avec reconnexion automatique.

import { empreinteEpinglee, transportNatif, urlWebSocket } from "./api";
import { bus, etat } from "./etat";
import { ecouterNatif, natif } from "./plateforme";
import type { Evenement } from "./types";

export type EtatConnexion = "connecte" | "connexion" | "deconnecte";

let socket: WebSocket | null = null;
let actif = false;
let tentative = 0;
let minuteurReconnexion: ReturnType<typeof setTimeout> | undefined;
let minuteurPing: ReturnType<typeof setInterval> | undefined;
let etatCourant: EtatConnexion = "deconnecte";
let detacherNatif: (() => void) | null = null;
let dernierMessage = 0;

function changerEtat(e: EtatConnexion): void {
  if (e === etatCourant) return;
  etatCourant = e;
  bus.emit("connexion", e);
}

export function etatConnexion(): EtatConnexion {
  return etatCourant;
}

/** Traite un message reçu du serveur. */
function recevoir(texte: string): void {
  dernierMessage = Date.now();
  if (texte === "pong") return;
  let ev: Evenement;
  try {
    ev = JSON.parse(texte) as Evenement;
  } catch {
    return;
  }
  if (ev.type === "clients") etat.clients = ev.data.nombre;
  bus.emit(`ws:${ev.type}`, "data" in ev ? ev.data : undefined);
}

function surOuverture(): void {
  const etaitReconnexion = tentative > 0;
  tentative = 0;
  dernierMessage = Date.now();
  changerEtat("connecte");
  // Après une coupure, des événements ont pu être manqués : on recharge.
  if (etaitReconnexion) bus.emit("ws:recharger");
}

function surFermeture(): void {
  socket = null;
  if (!actif) {
    changerEtat("deconnecte");
    return;
  }
  changerEtat("connexion");
  planifierReconnexion();
}

function planifierReconnexion(): void {
  clearTimeout(minuteurReconnexion);
  tentative++;
  // Attente exponentielle plafonnée à 15 s, avec un peu d'aléa.
  const delai = Math.min(15000, 500 * 2 ** Math.min(tentative, 5)) + Math.random() * 500;
  minuteurReconnexion = setTimeout(ouvrir, delai);
}

async function ouvrir(): Promise<void> {
  if (!actif) return;
  changerEtat("connexion");
  if (transportNatif()) {
    try {
      await natif.wsConnecter(urlWebSocket(), empreinteEpinglee());
    } catch {
      surFermeture();
    }
    return;
  }
  try {
    socket = new WebSocket(urlWebSocket());
  } catch {
    surFermeture();
    return;
  }
  socket.onopen = surOuverture;
  socket.onmessage = (e) => recevoir(typeof e.data === "string" ? e.data : "");
  socket.onclose = surFermeture;
  socket.onerror = () => socket?.close();
}

function envoyer(texte: string): void {
  if (transportNatif()) {
    natif.wsEnvoyer(texte).catch(() => undefined);
  } else if (socket?.readyState === WebSocket.OPEN) {
    socket.send(texte);
  }
}

/** Démarre la connexion temps réel. */
export async function demarrerTempsReel(): Promise<void> {
  arreterTempsReel();
  actif = true;
  tentative = 0;
  if (transportNatif() && !detacherNatif) {
    // La partie Rust relaie l'état et les messages de son WebSocket.
    detacherNatif = await ecouterNatif<{ type: string; texte?: string }>("scantock-ws", (m) => {
      if (m.type === "ouvert") surOuverture();
      else if (m.type === "message" && m.texte) recevoir(m.texte);
      else if (m.type === "ferme") surFermeture();
    });
  }
  ouvrir();
  // Ping applicatif : détecte une connexion silencieusement coupée (veille du téléphone...).
  minuteurPing = setInterval(() => {
    if (etatCourant !== "connecte") return;
    if (Date.now() - dernierMessage > 70000) {
      // Plus rien reçu depuis longtemps : on force la reconnexion.
      if (transportNatif()) natif.wsFermer().catch(() => undefined);
      else socket?.close();
      return;
    }
    envoyer("ping");
  }, 20000);
}

/** Arrête la connexion temps réel (déconnexion). */
export function arreterTempsReel(): void {
  actif = false;
  clearTimeout(minuteurReconnexion);
  clearInterval(minuteurPing);
  if (transportNatif()) natif.wsFermer().catch(() => undefined);
  socket?.close();
  socket = null;
  changerEtat("deconnecte");
}

// Retour au premier plan (téléphone sorti de veille) : reconnexion immédiate.
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "visible" && actif && etatCourant !== "connecte") {
    clearTimeout(minuteurReconnexion);
    tentative = Math.max(tentative, 1);
    ouvrir();
  }
});
window.addEventListener("online", () => {
  if (actif && etatCourant !== "connecte") {
    clearTimeout(minuteurReconnexion);
    ouvrir();
  }
});
