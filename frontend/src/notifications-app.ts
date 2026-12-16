// Notifications natives de l'application (Windows / Android) et pop-up de mise à jour.
// Sans effet dans le navigateur : tout est conditionné à l'application Tauri.

import { api } from "./api";
import { fenetre, h, toast } from "./dom";
import { bus, ecrireLocal, lireLocal } from "./etat";
import { nombre, t } from "./i18n";
import { estTauri, notifier, preparerNotifications, ouvrirExterne, versionApp } from "./plateforme";

/** Les notifications de rupture sont actives par défaut (désactivables dans les réglages). */
export function notifsRuptureActives(): boolean {
  return estTauri && lireLocal("notifs:rupture") !== "0";
}

export function definirNotifsRupture(actif: boolean): void {
  ecrireLocal("notifs:rupture", actif ? "1" : "0");
}

interface AlerteStock {
  nom: string;
  quantite: number;
  seuil: number;
  unite: string;
  rupture: boolean;
}

let demarre = false;

/** Démarre les notifications natives et la vérification de mise à jour (une seule fois). */
export function demarrerNotificationsApp(): void {
  if (!estTauri || demarre) return;
  demarre = true;

  // On demande la permission dès le démarrage : sur Android 13+ elle doit être
  // accordée avant la première notification.
  void preparerNotifications();

  bus.on("ws:alerte_stock", (d) => {
    if (!notifsRuptureActives()) return;
    const a = d as AlerteStock;
    const titre = a.rupture ? t("notif.rupture_titre") : t("notif.stock_bas_titre");
    const corps = a.rupture
      ? t("notif.rupture_corps", { nom: a.nom })
      : t("notif.stock_bas_corps", { nom: a.nom, stock: `${nombre(a.quantite)} ${a.unite}`.trim() });
    // Toujours visible dans l'application, même si l'OS masque la notification système.
    toast(`${titre} — ${corps}`, a.rupture ? "erreur" : "info", 6000);
    void notifier(titre, corps);
  });

  void verifierMajApp();
}

/** Vrai si `distante` est une version strictement plus récente que `locale`. */
function plusRecente(locale: string, distante: string): boolean {
  const l = locale.split(".").map((n) => parseInt(n, 10) || 0);
  const d = distante.split(".").map((n) => parseInt(n, 10) || 0);
  for (let i = 0; i < Math.max(l.length, d.length); i++) {
    const a = l[i] ?? 0;
    const b = d[i] ?? 0;
    if (b > a) return true;
    if (b < a) return false;
  }
  return false;
}

/**
 * Compare la version de l'application à celle du serveur (qui se met à jour tout
 * seul). Si le serveur est plus récent, propose de télécharger la nouvelle app.
 */
async function verifierMajApp(): Promise<void> {
  const vApp = await versionApp();
  if (!vApp) return;
  let statut: { version?: string; depot?: string };
  try {
    statut = await api<{ version?: string; depot?: string }>("GET", "/statut");
  } catch {
    return;
  }
  const vServeur = statut.version;
  if (!vServeur || !plusRecente(vApp, vServeur)) return;
  // Ne pas reproposer une version que l'utilisateur a choisi d'ignorer.
  if (lireLocal("maj-app:ignoree") === vServeur) return;

  const depot = (statut.depot ?? "https://github.com/hugu641/Scantock").replace(/\/+$/, "");
  const url = `${depot}/releases/latest`;

  const f = fenetre(
    t("maj_app.titre"),
    h(
      "div",
      null,
      h("p", null, t("maj_app.dispo", { version: vServeur, actuelle: vApp })),
      h("p", { class: "discret petit" }, t("maj_app.aide")),
      h(
        "div",
        { class: "actions" },
        h(
          "button",
          { class: "btn", on: { click: () => { ecrireLocal("maj-app:ignoree", vServeur); f.fermer(); } } },
          t("maj_app.ignorer"),
        ),
        h("button", { class: "btn", on: { click: () => f.fermer() } }, t("maj_app.plus_tard")),
        h(
          "button",
          { class: "btn btn-primaire", on: { click: () => { void ouvrirExterne(url); f.fermer(); } } },
          t("maj_app.telecharger"),
        ),
      ),
    ),
  );
}
