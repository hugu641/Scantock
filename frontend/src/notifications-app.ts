// Notifications natives de l'application (Windows / Android) et pop-up de mise à jour.
// Sans effet dans le navigateur : tout est conditionné à l'application Tauri.

import { api } from "./api";
import { fenetre, h, icone, toast } from "./dom";
import { bus, ecrireLocal, lireLocal } from "./etat";
import { allerA } from "./navigation";
import { nombre, t } from "./i18n";
import { ecouterNatif, estAndroid, estTauri, natif, notifier, preparerNotifications, ouvrirExterne, versionApp } from "./plateforme";

/** Dernière release publiée (renvoyée par le serveur depuis GitHub). */
interface DerniereRelease {
  version: string;
  tag: string;
  nom: string;
  notes: string;
  url: string;
  date: string;
  apk: string | null;
  installeur_windows: string | null;
  appimage_linux?: string | null;
}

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
    // PC : alerte dessinée par Scantock, que le mode « Ne pas déranger » de Windows ne masque pas.
    if (surPc) void natif.afficherAlerte(titre, corps).catch(() => undefined);
  });

  if (surPc) demarrerModePc();

  void verifierMajApp();
}

const surPc = estTauri && !estAndroid;

/** Rafraîchit la pastille « alerte » : nombre d'articles en manque. */
async function majPastille(): Promise<void> {
  try {
    const liste = await api<unknown[]>("GET", "/produits?stock_bas=true");
    await natif.majPastille(liste.length);
  } catch {
    /* hors ligne : on garde l'état précédent */
  }
}

/** Application PC : démarrage automatique, pastille d'alerte, navigation depuis les alertes. */
function demarrerModePc(): void {
  // Activé par défaut à la première utilisation (désactivable dans les réglages).
  if (lireLocal("pc:autostart-init") !== "1") {
    ecrireLocal("pc:autostart-init", "1");
    void natif.definirDemarrageAuto(true).catch(() => undefined);
  }
  void ecouterNatif<string>("scantock-aller", (route) => allerA(route));
  let minuteur: number | undefined;
  const differe = () => {
    window.clearTimeout(minuteur);
    minuteur = window.setTimeout(() => void majPastille(), 1500);
  };
  bus.on("ws:produit", differe);
  bus.on("ws:alerte_stock", differe);
  window.setInterval(() => void majPastille(), 5 * 60 * 1000);
  void majPastille();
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
 * Transforme les notes d'une release (markdown GitHub) en une liste de puces
 * lisibles : on retire les titres, les liens « by @x in … » et le « Full Changelog ».
 */
function formaterNotes(notes: string): string[] {
  return notes
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l && !/^#{1,6}\s/.test(l) && !/^\*\*/.test(l) && !/^full changelog/i.test(l))
    .map((l) =>
      l
        .replace(/^[-*]\s+/, "")
        .replace(/\s+by @\S+(\s+in\s+\S+)?$/i, "")
        .replace(/\s+in\s+https?:\/\/\S+$/i, "")
        .replace(/`/g, "")
        .trim(),
    )
    .filter(Boolean)
    .slice(0, 8);
}

/**
 * Compare la version de l'application à la dernière release publiée sur GitHub
 * (récupérée via le serveur). Si une version plus récente existe, affiche un
 * popup avec les nouveautés et un bouton de téléchargement.
 *
 * « Plus tard » referme sans rien enregistrer : le popup réapparaît au prochain
 * lancement. « Ignorer cette version » n'affiche plus cette version précise.
 */
interface EtatMajNatif {
  etat: "telechargement" | "installation" | "permission" | "erreur";
  valeur: number;
  message: string;
}

async function verifierMajApp(): Promise<void> {
  const vApp = await versionApp();
  if (!vApp) return;
  let rep: { release: DerniereRelease | null };
  try {
    rep = await api<{ release: DerniereRelease | null }>("GET", "/derniere-release");
  } catch {
    return;
  }
  const r = rep.release;
  if (!r || !r.version || !plusRecente(vApp, r.version)) return;
  if (lireLocal("maj-app:ignoree") === r.version) return;

  const nouveautes = formaterNotes(r.notes);
  // Téléchargement : APK direct sur Android, sinon la page de la release.
  const lienTelecharger = (estAndroid && r.apk) || r.url || `https://github.com/hugu641/Scantock/releases/latest`;

  // Mise à jour dans l'application, sans passer par une page GitHub :
  // - Android : pont natif ScantockMaj (télécharge l'APK puis ouvre l'installation) ;
  // - Windows (application) : l'installateur est téléchargé puis lancé.
  const pontNatif = (window as unknown as { ScantockMaj?: { installer(url: string): void } }).ScantockMaj;
  // PC : Windows (installateur) ou Linux en AppImage (remplacée sur place).
  const estWindows = /windows/i.test(navigator.userAgent);
  const surWindows = estTauri && !estAndroid && (await natif.majAutoPossible().catch(() => false));
  const lienDirect = estAndroid ? r.apk : surWindows ? (estWindows ? r.installeur_windows : (r.appimage_linux ?? null)) : null;
  const installerDansApp = !!lienDirect && (estAndroid ? !!pontNatif : surWindows);
  const etatMaj = h("div", { class: "maj-etat discret petit" });
  const barre = h("div", { class: "maj-barre", hidden: true }, h("div", { class: "maj-barre-remplie" }));
  const boutonTelecharger = h(
    "button",
    { class: "btn btn-primaire" },
    icone("telecharger"),
    installerDansApp ? t("maj_app.installer") : t("maj_app.telecharger"),
  );
  const surEtat = (e: EtatMajNatif) => {
    if (e.etat === "telechargement") {
      barre.hidden = false;
      (barre.firstElementChild as HTMLElement).style.width = `${e.valeur}%`;
      etatMaj.textContent = t("maj_app.telechargement", { pct: e.valeur });
    } else if (e.etat === "installation") {
      etatMaj.textContent = surWindows ? t("maj_app.installation_pc") : t("maj_app.installation");
    } else if (e.etat === "permission") {
      etatMaj.textContent = t("maj_app.permission");
      boutonTelecharger.removeAttribute("disabled");
    } else if (e.etat === "erreur") {
      // Repli : on ouvre le téléchargement dans le navigateur.
      etatMaj.textContent = t("maj_app.echec", { detail: e.message });
      boutonTelecharger.removeAttribute("disabled");
      void ouvrirExterne(lienTelecharger);
    }
  };
  boutonTelecharger.addEventListener("click", () => {
    if (!installerDansApp || !lienDirect) {
      void ouvrirExterne(lienTelecharger);
      f.fermer();
      return;
    }
    boutonTelecharger.setAttribute("disabled", "");
    etatMaj.textContent = t("maj_app.telechargement", { pct: 0 });
    if (surWindows) {
      void ecouterNatif<{ etat: EtatMajNatif["etat"]; pourcentage: number; message: string }>("scantock-maj", (e) =>
        surEtat({ etat: e.etat, valeur: e.pourcentage, message: e.message }),
      );
      natif.installerMiseAJour(lienDirect).catch((e) => surEtat({ etat: "erreur", valeur: 0, message: String(e) }));
    } else if (pontNatif) {
      (window as unknown as { __majEtat?: (e: EtatMajNatif) => void }).__majEtat = surEtat;
      pontNatif.installer(lienDirect);
    }
  });

  let f: { fermer: () => void; corps: HTMLElement };
  const contenu = h(
    "div",
    { class: "maj-popup" },
    h(
      "div",
      { class: "maj-entete" },
      h("span", { class: "maj-emoji" }, "🎉"),
      h(
        "div",
        null,
        h("strong", { class: "maj-version" }, r.nom || `Scantock ${r.version}`),
        h("div", { class: "discret petit" }, t("maj_app.version_actuelle", { actuelle: vApp })),
      ),
    ),
    nouveautes.length
      ? h(
          "div",
          { class: "maj-notes" },
          h("div", { class: "maj-notes-titre" }, t("maj_app.changements")),
          h("ul", null, nouveautes.map((l) => h("li", null, l))),
        )
      : h("p", { class: "discret petit maj-pas-de-notes" }, t("maj_app.pas_de_notes")),
    r.url
      ? h(
          "button",
          { class: "lien-bouton maj-details", on: { click: () => void ouvrirExterne(r.url) } },
          t("maj_app.voir_details"),
        )
      : null,
    h(
      "div",
      { class: "actions maj-actions" },
      h("button", { class: "btn", on: { click: () => f.fermer() } }, t("maj_app.plus_tard")),
      boutonTelecharger,
    ),
    barre,
    etatMaj,
    h(
      "button",
      {
        class: "lien-bouton discret petit maj-ignorer",
        on: { click: () => { ecrireLocal("maj-app:ignoree", r.version); f.fermer(); } },
      },
      t("maj_app.ignorer"),
    ),
  );
  f = fenetre(t("maj_app.titre"), contenu);
}
