// Page « téléphone douchette » : ouverte sur le téléphone en scannant le QR affiché
// sur le PC. Aucune connexion n'est nécessaire : le lien secret autorise uniquement
// l'envoi de codes vers ce PC.

import { api, ErreurApi } from "../api";
import { h, icone, remplacer } from "../dom";
import { t } from "../i18n";
import { bip, cameraDisponible, normaliserCode, scannerCamera } from "../scanner";

export function pageTelecommande(racine: HTMLElement, jeton: string): void {
  const chemin = `/scan-distant/${encodeURIComponent(jeton)}`;
  const zone = h("div", { class: "carte carte-etroite telecommande" });
  const historique = h("ul", { class: "historique-distant" });
  remplacer(racine, h("div", { class: "ecran-centre" }, h("div", null, zone)));

  /** Envoie un code au PC ; renvoie le message à afficher. */
  const envoyer = async (brut: string): Promise<string> => {
    const code = normaliserCode(brut);
    if (!code) return "";
    await api("POST", `${chemin}/code`, { code });
    historique.prepend(h("li", null, h("span", { class: "coche" }, "✓"), h("code", null, code)));
    while (historique.children.length > 8) historique.lastElementChild?.remove();
    return t("telecommande.envoye", { code });
  };

  const erreur = (e: unknown) => {
    const expire = e instanceof ErreurApi && e.code === "appairage_expire";
    remplacer(
      zone,
      h("h1", null, expire ? t("telecommande.expire_titre") : t("demarrage.injoignable")),
      h("p", null, e instanceof Error ? e.message : String(e)),
      h("button", { class: "btn btn-primaire btn-large", on: { click: () => window.location.reload() } }, t("commun.reessayer")),
    );
  };

  const afficher = (info: { utilisateur: string; nom_entreprise: string | null }) => {
    const saisie = h("input", { type: "text", inputmode: "text", placeholder: t("telecommande.saisie"), autocomplete: "off" });
    const envoyerSaisie = () => {
      const v = saisie.value;
      saisie.value = "";
      envoyer(v)
        .then(() => bip(true))
        .catch((e) => {
          bip(false);
          erreur(e);
        });
    };
    saisie.addEventListener("keydown", (e) => {
      if (e.key === "Enter") envoyerSaisie();
    });
    const camera = cameraDisponible();
    remplacer(
      zone,
      h("div", { class: "connexion-marque" }, h("span", { class: "logo-defaut grand" }, icone("scanner")), h("h1", null, info.nom_entreprise || "Scantock")),
      h("p", { class: "centre" }, t("telecommande.relie", { nom: info.utilisateur })),
      camera
        ? h(
            "button",
            {
              class: "btn btn-primaire btn-geant",
              on: {
                click: () =>
                  void scannerCamera({ rafale: true, titre: t("telecommande.titre"), surCode: envoyer }).catch((e) => erreur(e)),
              },
            },
            icone("camera"),
            t("telecommande.scanner"),
          )
        : h("p", { class: "avertissement" }, t("scan.https_requis")),
      h("p", { class: "discret petit centre" }, t("telecommande.aide")),
      h("div", { class: "ligne" }, saisie, h("button", { class: "btn", on: { click: envoyerSaisie } }, t("telecommande.envoyer"))),
      historique,
    );
  };

  remplacer(zone, h("p", { class: "centre" }, h("span", { class: "spinner" }), t("commun.chargement")));
  api<{ utilisateur: string; nom_entreprise: string | null }>("GET", chemin).then(afficher).catch(erreur);
}
