// Internationalisation minimale.
//
// Les textes sont rangés par langue dans des dictionnaires plats (`fr.ts`).
// Pour ajouter l'anglais : créer `en.ts` avec les mêmes clés et l'ajouter à `LANGUES`.

import { fr } from "./fr";

export type Dictionnaire = Record<string, string>;

const LANGUES: Record<string, Dictionnaire> = { fr };

let langue = "fr";

/** Change la langue de l'interface (si elle est disponible). */
export function choisirLangue(code: string): void {
  if (LANGUES[code]) {
    langue = code;
    document.documentElement.lang = code;
  }
}

/** Langue courante. */
export function langueCourante(): string {
  return langue;
}

/**
 * Traduit une clé. Les paramètres `{nom}` sont remplacés par les valeurs fournies.
 * Une clé absente est renvoyée telle quelle (visible pendant le développement).
 */
export function t(cle: string, params?: Record<string, string | number>): string {
  let texte = LANGUES[langue]?.[cle] ?? LANGUES.fr[cle] ?? cle;
  if (params) {
    for (const [k, v] of Object.entries(params)) texte = texte.split(`{${k}}`).join(String(v));
  }
  return texte;
}

/** Formate un nombre selon la langue (virgule décimale en français). */
export function nombre(v: number, decimales = 3): string {
  return new Intl.NumberFormat(langue, { maximumFractionDigits: decimales }).format(v);
}

/** Formate un montant. */
export function montant(v: number, devise = "EUR"): string {
  try {
    return new Intl.NumberFormat(langue, { style: "currency", currency: devise }).format(v);
  } catch {
    return `${nombre(v, 2)} ${devise}`;
  }
}

/** Formate une date ISO en date + heure locales. */
export function dateHeure(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return new Intl.DateTimeFormat(langue, { dateStyle: "short", timeStyle: "short" }).format(d);
}

/** Date relative courte (« il y a 5 min »). */
export function dateRelative(iso: string): string {
  const d = new Date(iso).getTime();
  const ecart = (Date.now() - d) / 1000;
  if (Number.isNaN(ecart)) return iso;
  const rtf = new Intl.RelativeTimeFormat(langue, { numeric: "auto" });
  if (ecart < 45) return t("date.a_l_instant");
  if (ecart < 3600) return rtf.format(-Math.round(ecart / 60), "minute");
  if (ecart < 86400) return rtf.format(-Math.round(ecart / 3600), "hour");
  if (ecart < 7 * 86400) return rtf.format(-Math.round(ecart / 86400), "day");
  return dateHeure(iso);
}
