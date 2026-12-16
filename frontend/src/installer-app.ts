// Invite à ajouter Scantock à l'écran d'accueil du téléphone (PWA) : l'interface
// web s'ouvre alors en plein écran, comme une vraie application.
//
// - iPhone / iPad : Apple n'autorise pas l'installation en un clic ; on explique
//   les deux gestes (Partager → Sur l'écran d'accueil).
// - Android (Chrome) : vrai bouton « Installer » quand le navigateur le permet,
//   sinon explication via le menu du navigateur.
// Sans effet dans l'application Tauri, sur ordinateur, ou si déjà installée.

import { fenetre, h, icone, remplacer } from "./dom";
import { ecrireLocal, lireLocal } from "./etat";
import { t } from "./i18n";
import { estTauri } from "./plateforme";

/** Après un « Plus tard », on ne redemande pas avant ce délai. */
const DELAI_REDEMANDE_MS = 30 * 24 * 3600 * 1000;
const CLE_MASQUE = "installer:masque";

interface EvenementInstallation extends Event {
  prompt: () => Promise<void>;
  userChoice: Promise<{ outcome: "accepted" | "dismissed" }>;
}

// Chrome émet cet événement très tôt : on l'écoute dès le chargement du module.
let invite: EvenementInstallation | null = null;
if (typeof window !== "undefined") {
  window.addEventListener("beforeinstallprompt", (e) => {
    e.preventDefault();
    invite = e as EvenementInstallation;
  });
  window.addEventListener("appinstalled", () => {
    invite = null;
    document.querySelector(".invite-installation")?.remove();
  });
}

const ua = typeof navigator !== "undefined" ? navigator.userAgent : "";
/** iPhone, iPod ou iPad (iPadOS se présente comme un Mac tactile). */
const estIos = /iphone|ipod|ipad/i.test(ua) || (typeof navigator !== "undefined" && navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1);
const estAndroidNavigateur = /android/i.test(ua);

/** Vrai si la page est déjà ouverte depuis l'écran d'accueil (mode « appli »). */
function dejaInstallee(): boolean {
  try {
    if (window.matchMedia("(display-mode: standalone)").matches) return true;
  } catch {
    /* matchMedia indisponible */
  }
  return (navigator as Navigator & { standalone?: boolean }).standalone === true;
}

function masqueRecemment(): boolean {
  const v = Number(lireLocal(CLE_MASQUE));
  return Number.isFinite(v) && v > 0 && Date.now() - v < DELAI_REDEMANDE_MS;
}

/**
 * Affiche l'invitation si elle est pertinente (à appeler après la connexion).
 * Si la visite guidée d'un nouveau compte est en cours, on attend sa fin pour ne
 * pas superposer deux invitations.
 */
export function proposerInstallation(): void {
  if (estTauri || dejaInstallee() || masqueRecemment()) return;
  if (!estIos && !estAndroidNavigateur) return;
  if (document.querySelector(".invite-installation")) return;
  if (document.querySelector(".tuto")) {
    let essais = 0;
    const attente = window.setInterval(() => {
      if (!document.querySelector(".tuto") || ++essais > 400) {
        window.clearInterval(attente);
        proposerInstallation();
      }
    }, 1500);
    return;
  }

  const fermer = () => {
    ecrireLocal(CLE_MASQUE, String(Date.now()));
    bandeau.remove();
  };

  const actions = h("div", { class: "invite-actions" });
  const bandeau = h(
    "div",
    { class: "invite-installation", role: "region", "aria-label": t("installer.titre") },
    h("img", { src: "./icons/apple-touch-icon.png", alt: "", class: "invite-icone" }),
    h(
      "div",
      { class: "invite-texte" },
      h("strong", null, t("installer.titre")),
      h("span", { class: "discret petit" }, t("installer.accroche")),
    ),
    actions,
    h("button", { class: "btn-icone invite-fermer", type: "button", "aria-label": t("installer.plus_tard"), on: { click: fermer } }, icone("fermer")),
  );

  if (invite) {
    // Android / Chrome : installation en un clic.
    remplacer(
      actions,
      h(
        "button",
        {
          class: "btn btn-primaire btn-petit",
          type: "button",
          on: {
            click: async () => {
              const e = invite;
              if (!e) return;
              await e.prompt();
              const choix = await e.userChoice.catch(() => null);
              invite = null;
              if (choix?.outcome === "accepted") bandeau.remove();
              else fermer();
            },
          },
        },
        t("installer.installer"),
      ),
    );
  } else {
    // iPhone (ou Android sans invite) : étapes expliquées.
    remplacer(
      actions,
      h(
        "button",
        { class: "btn btn-primaire btn-petit", type: "button", on: { click: () => etapes() } },
        t("installer.comment"),
      ),
    );
  }
  document.body.append(bandeau);
}

/** Explique les gestes à faire pour ajouter l'application à l'écran d'accueil. */
function etapes(): void {
  const liste = estIos
    ? [
        h("li", null, t("installer.ios_1"), " ", icone("envoyer", "icone icone-inline")),
        h("li", null, t("installer.ios_2")),
        h("li", null, t("installer.ios_3")),
      ]
    : [h("li", null, t("installer.android_1")), h("li", null, t("installer.android_2"))];
  const f = fenetre(
    t("installer.titre"),
    h(
      "div",
      { class: "installer-etapes" },
      h("p", null, t("installer.explication")),
      h("ol", null, liste),
      estIos ? h("p", { class: "discret petit" }, t("installer.ios_safari")) : null,
      h("div", { class: "actions" }, h("button", { class: "btn btn-primaire", type: "button", on: { click: () => f.fermer() } }, t("installer.compris"))),
    ),
  );
}
