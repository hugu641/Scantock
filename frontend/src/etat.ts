// État global de l'interface : session, réglages, référentiels, bus d'événements.

import { api, definirJeton } from "./api";
import type { Categorie, Emplacement, Reglages, Role, Statut, Utilisateur } from "./types";

type Ecouteur = (charge?: unknown) => void;
const ecouteurs = new Map<string, Set<Ecouteur>>();

/** Bus d'événements de l'interface. */
export const bus = {
  on(evt: string, fn: Ecouteur): () => void {
    if (!ecouteurs.has(evt)) ecouteurs.set(evt, new Set());
    ecouteurs.get(evt)!.add(fn);
    return () => ecouteurs.get(evt)?.delete(fn);
  },
  emit(evt: string, charge?: unknown): void {
    ecouteurs.get(evt)?.forEach((fn) => {
      try {
        fn(charge);
      } catch (e) {
        console.error(e);
      }
    });
  },
};

/** Données partagées par toutes les pages. */
export const etat = {
  utilisateur: null as Utilisateur | null,
  statut: null as Statut | null,
  reglages: {} as Reglages,
  categories: [] as Categorie[],
  emplacements: [] as Emplacement[],
  clients: 0,
};

/** Préfixe des clés de stockage local (par serveur, pour l'application multi-serveurs). */
let prefixeStockage = "scantock";

export function definirPrefixeStockage(p: string): void {
  prefixeStockage = `scantock:${p}`;
}

/** Lecture tolérante du stockage local (peut être indisponible). */
export function lireLocal(cle: string): string | null {
  try {
    return localStorage.getItem(`${prefixeStockage}:${cle}`);
  } catch {
    return null;
  }
}

export function ecrireLocal(cle: string, valeur: string | null): void {
  try {
    if (valeur === null) localStorage.removeItem(`${prefixeStockage}:${cle}`);
    else localStorage.setItem(`${prefixeStockage}:${cle}`, valeur);
  } catch {
    /* stockage indisponible : sans conséquence */
  }
}

/** Ouvre la session localement. */
export function ouvrirSession(jeton: string, u: Utilisateur): void {
  definirJeton(jeton);
  ecrireLocal("jeton", jeton);
  etat.utilisateur = u;
}

/** Ferme la session localement. */
export function fermerSession(): void {
  definirJeton(null);
  ecrireLocal("jeton", null);
  etat.utilisateur = null;
}

/** Vrai si l'utilisateur a au moins ce rôle. */
export function peut(role: Role): boolean {
  const ordre: Role[] = ["lecture", "utilisateur", "admin"];
  const u = etat.utilisateur;
  return !!u && ordre.indexOf(u.role) >= ordre.indexOf(role);
}

/** Recharge catégories et emplacements. */
export async function chargerReferentiels(): Promise<void> {
  const [c, e] = await Promise.all([api<Categorie[]>("GET", "/categories"), api<Emplacement[]>("GET", "/emplacements")]);
  etat.categories = c;
  etat.emplacements = e;
  bus.emit("referentiels");
}

/** Recharge les réglages. */
export async function chargerReglages(): Promise<void> {
  etat.reglages = await api<Reglages>("GET", "/reglages");
  bus.emit("reglages");
}

/** Unités proposées dans les formulaires. */
export function unites(): string[] {
  try {
    const u = JSON.parse(etat.reglages.unites ?? "[]");
    if (Array.isArray(u) && u.length) return u.map(String);
  } catch {
    /* valeur invalide : unités par défaut */
  }
  return ["pièce", "m", "kg", "L"];
}

/** Vrai si le suivi des prix d'achat et de la valeur du stock est activé. */
export function suiviPrix(): boolean {
  return etat.reglages.suivi_prix === "1";
}

/** Devise d'affichage. */
export function devise(): string {
  return etat.reglages.devise || "EUR";
}
