// Alertes de stock à l'écran (application, PC, téléphone) et pop-up de mise à jour.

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
  produit_id?: number;
  nom: string;
  quantite: number;
  seuil: number;
  unite: string;
  rupture: boolean;
}

let demarre = false;
const surPc = estTauri && !estAndroid;

/** Alertes récentes regroupées dans une seule fenêtre (PC), par article. */
const recentes = new Map<number | string, AlerteStock & { quand: number }>();
/** Durée pendant laquelle une alerte reste dans le regroupement. */
const DUREE_REGROUPEMENT_MS = 60_000;
let minuteurAlerte: number | undefined;

/** Texte court d'une alerte : « Plus que 2 pièces (seuil 5) » ou « Plus rien en stock ». */
function detailAlerte(a: AlerteStock): string {
  return a.rupture
    ? t("notif.plus_rien")
    : t("notif.plus_que", { stock: `${nombre(a.quantite)} ${a.unite}`.trim(), seuil: nombre(a.seuil) });
}

/** Ouvre l'article concerné (ou la liste des manques). */
function voirAlerte(a: AlerteStock): void {
  allerA(a.produit_id ? `produit/${a.produit_id}` : "manque");
}

/** PC : affiche (ou met à jour) la fenêtre d'alerte Scantock avec toutes les alertes récentes. */
function afficherFenetreAlerte(): void {
  const maintenant = Date.now();
  for (const [cle, a] of recentes) if (maintenant - a.quand > DUREE_REGROUPEMENT_MS) recentes.delete(cle);
  const liste = Array.from(recentes.values())
    .sort((x, y) => Number(y.rupture) - Number(x.rupture) || y.quand - x.quand)
    .map((a) => ({ id: a.produit_id ?? 0, nom: a.nom, quantite: a.quantite, seuil: a.seuil, unite: a.unite, rupture: a.rupture }));
  if (!liste.length) return;
  // Hauteur de la carte : une alerte détaillée, ou une liste de 4 lignes au plus.
  const lignes = Math.min(liste.length, 4);
  const hauteur = liste.length === 1 ? 176 : 150 + lignes * 30 + (liste.length > 4 ? 20 : 0);
  void natif.afficherAlerte(JSON.stringify({ alertes: liste }), hauteur).catch(() => undefined);
}

/**
 * Alertes de stock à l'écran, sur toutes les plateformes :
 * - application au premier plan : notification dans l'application (avec « Voir ») ;
 * - PC en arrière-plan : fenêtre d'alerte Scantock (regroupée si plusieurs arrivent) ;
 * - Android en arrière-plan : notification du téléphone.
 */
function ecouterAlertes(): void {
  bus.on("ws:alerte_stock", (d) => {
    if (estTauri && !notifsRuptureActives()) return;
    const a = d as AlerteStock;
    const titre = a.rupture ? t("notif.rupture_titre") : t("notif.stock_bas_titre");
    const auPremierPlan = document.visibilityState === "visible" && document.hasFocus();

    if (auPremierPlan || !estTauri) {
      toast(`${a.nom} · ${detailAlerte(a)}`, a.rupture ? "erreur" : "alerte", a.rupture ? 9000 : 7000, {
        titre,
        action: { libelle: t("notif.voir"), surClic: () => voirAlerte(a) },
      });
    }
    if (!estTauri || auPremierPlan) return;

    if (surPc) {
      recentes.set(a.produit_id ?? a.nom, { ...a, quand: Date.now() });
      // Petit délai : plusieurs alertes rapprochées s'affichent dans une seule fenêtre.
      window.clearTimeout(minuteurAlerte);
      minuteurAlerte = window.setTimeout(afficherFenetreAlerte, 700);
    } else {
      void notifier(titre, `${a.nom} — ${detailAlerte(a)}`);
    }
  });
}

/** Démarre les notifications (et, dans l'application, la vérification de mise à jour). */
export function demarrerNotificationsApp(): void {
  if (demarre) return;
  demarre = true;
  ecouterAlertes();
  if (!estTauri) return;

  // On demande la permission dès le démarrage : sur Android 13+ elle doit être
  // accordée avant la première notification.
  if (estAndroid) void preparerNotifications();
  if (surPc) demarrerModePc();
  void verifierMajApp();
}

/** Rafraîchit la pastille « alerte » : nombre d'articles en manque, dont en rupture. */
async function majPastille(): Promise<void> {
  try {
    const liste = await api<{ quantite: number }[]>("GET", "/produits?stock_bas=true");
    await natif.majPastille(liste.length, liste.filter((p) => p.quantite <= 0).length);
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
  bus.on("ws:produit_supprime", differe);
  bus.on("ws:recharger", differe);
  bus.on("ws:alerte_stock", differe);
  window.setInterval(() => void majPastille(), 5 * 60 * 1000);
  // Laisse l'interface finir de s'afficher avant de créer la pastille.
  window.setTimeout(() => void majPastille(), 2000);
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
