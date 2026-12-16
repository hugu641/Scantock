// Premier lancement de l'application (Tauri) : choix du mode serveur ou client.

import { api, candidatsServeur, configurerServeurs } from "../api";
import { champ, confirmer, h, icone, occupe, remplacer, toastErreur } from "../dom";
import { t } from "../i18n";
import { natif, type ServeurDecouvert } from "../plateforme";
import { cameraDisponible, scannerCamera } from "../scanner";
import type { Statut } from "../types";
import { empreinteLisible } from "./reglages";

/** Analyse le contenu d'un QR de connexion : `https://ip:8443/#scantock-fp=…`. */
export function analyserQrConnexion(texte: string): { url: string; empreinte: string | null } {
  let brut = texte.trim();
  if (!/^https?:\/\//i.test(brut)) brut = `http://${brut}`;
  const u = new URL(brut);
  const fp = /scantock-fp=([0-9a-f]{64})/i.exec(u.hash)?.[1]?.toLowerCase() ?? null;
  return { url: `${u.protocol}//${u.host}`, empreinte: fp };
}

export function pageDemarrage(racine: HTMLElement, surTermine: () => void): void {
  const carte = h("div", { class: "carte carte-moyenne" });
  remplacer(
    racine,
    h(
      "div",
      { class: "ecran-centre" },
      h("div", null, h("div", { class: "connexion-marque" }, h("span", { class: "logo-defaut grand" }, icone("stock")), h("h1", null, t("demarrage.bienvenue"))), carte),
    ),
  );
  choixMode(carte, surTermine);
}

function choixMode(carte: HTMLElement, surTermine: () => void): void {
  const serveur = h("button", { class: "choix-mode" }, icone("serveur", "icone grande"), h("strong", null, t("demarrage.mode_serveur")), h("span", null, t("demarrage.mode_serveur_detail")));
  serveur.addEventListener("click", () =>
    void occupe(serveur, async () => {
      await natif.ecrireConfig({ mode: "serveur", url: null, empreinte: null });
      surTermine();
    }),
  );
  const client = h(
    "button",
    { class: "choix-mode", on: { click: () => modeClient(carte, surTermine) } },
    icone("wifi", "icone grande"),
    h("strong", null, t("demarrage.mode_client")),
    h("span", null, t("demarrage.mode_client_detail")),
  );
  remplacer(carte, h("p", null, t("demarrage.question")), h("div", { class: "choix-modes" }, serveur, client), h("p", { class: "discret petit" }, t("demarrage.modifiable")));
}

/**
 * Vérifie et enregistre la connexion à un serveur.
 * `candidats` : autres adresses du même serveur (découverte réseau) à mémoriser
 * pour la connexion automatique.
 */
async function connecter(url: string, empreinte: string | null, surTermine: () => void, candidats: string[] = []): Promise<void> {
  let fp = empreinte;
  if (url.startsWith("https://") && !fp) {
    // Pas d'empreinte (saisie manuelle) : on récupère celle présentée et on la fait confirmer.
    const sonde = await natif.sonder(url);
    if (!sonde.empreinte) throw new Error(t("demarrage.empreinte_introuvable"));
    const ok = await confirmer(t("demarrage.confirmer_empreinte", { empreinte: empreinteLisible(sonde.empreinte) }), t("demarrage.faire_confiance"));
    if (!ok) return;
    fp = sonde.empreinte;
  }
  // L'adresse choisie d'abord, puis les autres adresses connues du serveur.
  configurerServeurs([url, ...candidats], url.startsWith("https://") ? fp : null);
  const statut = await api<Statut>("GET", "/statut");
  if (statut.application !== "Scantock") throw new Error(t("demarrage.pas_scantock"));
  await natif.ecrireConfig({
    mode: "client",
    url,
    urls: candidatsServeur(),
    empreinte: url.startsWith("https://") ? fp : null,
  });
  surTermine();
}

function modeClient(carte: HTMLElement, surTermine: () => void): void {
  const listeServeurs = h("div", { class: "liste-serveurs" });
  const adresse = h("input", { type: "url", placeholder: "https://192.168.1.10:8443", autocomplete: "off", inputmode: "url" });

  const chercher = async () => {
    remplacer(listeServeurs, h("p", { class: "discret" }, h("span", { class: "spinner" }), t("demarrage.recherche")));
    try {
      const serveurs = await natif.decouvrir(3000);
      remplacer(
        listeServeurs,
        serveurs.length ? serveurs.map((s) => boutonServeur(s)) : h("p", { class: "discret" }, t("demarrage.aucun_serveur")),
      );
    } catch (e) {
      remplacer(listeServeurs, h("p", { class: "discret" }, String((e as Error)?.message ?? e)));
    }
  };

  // Toutes les adresses du serveur découvert (toutes ses IP locales), pour la
  // connexion automatique.
  const urlsServeur = (s: ServeurDecouvert): string[] =>
    (s.adresses.length ? s.adresses : [s.hote]).map((ip) =>
      s.port_https && s.empreinte ? `https://${ip}:${s.port_https}` : `http://${ip}:${s.port_http}`,
    );

  const boutonServeur = (s: ServeurDecouvert) => {
    const urls = urlsServeur(s);
    const url = urls[0];
    const b = h("button", { class: "ligne-serveur" }, icone("serveur"), h("span", null, h("strong", null, s.nom), h("br"), h("span", { class: "discret petit" }, url)));
    b.addEventListener("click", () => void occupe(b, () => connecter(url, s.empreinte, surTermine, urls)));
    return b;
  };

  const valider = h("button", { class: "btn btn-primaire", type: "submit" }, t("demarrage.connecter"));
  const form = h(
    "form",
    {
      on: {
        submit: (e) => {
          e.preventDefault();
          void occupe(valider, async () => {
            const { url, empreinte } = analyserQrConnexion(adresse.value);
            await connecter(url, empreinte, surTermine);
          });
        },
      },
    },
    champ(t("demarrage.adresse"), adresse, t("demarrage.adresse_aide")),
    h("div", { class: "actions" }, valider),
  );

  const scanQr = h("button", { class: "btn btn-primaire btn-large", disabled: !cameraDisponible() }, icone("qr"), t("demarrage.scanner_qr"));
  scanQr.addEventListener("click", () =>
    void scannerCamera({
      titre: t("demarrage.scanner_qr"),
      surCode: async (texte) => {
        const { url, empreinte } = analyserQrConnexion(texte);
        await connecter(url, empreinte, surTermine);
      },
    }).catch(toastErreur),
  );

  remplacer(
    carte,
    h("div", { class: "pave-entete" }, h("button", { class: "btn-icone", "aria-label": t("commun.retour"), on: { click: () => choixMode(carte, surTermine) } }, icone("retour")), h("h2", null, t("demarrage.mode_client"))),
    scanQr,
    h("p", { class: "discret petit" }, t("demarrage.qr_aide")),
    h("h3", null, t("demarrage.serveurs_detectes")),
    listeServeurs,
    h("button", { class: "btn btn-petit", on: { click: () => void chercher() } }, t("demarrage.actualiser")),
    h("h3", null, t("demarrage.saisie_manuelle")),
    form,
  );
  void chercher();
}
