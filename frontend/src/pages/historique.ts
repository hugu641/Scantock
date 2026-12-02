// Historique des mouvements : filtres, pagination, nouveaux mouvements en direct, export CSV.

import { api, requete } from "../api";
import { chargement, ligneMouvement, vide } from "../composants";
import { differer, h, icone, liste, remplacer, toastErreur } from "../dom";
import { bus } from "../etat";
import { t } from "../i18n";
import type { Parametres } from "../main";
import type { Mouvement, PageMouvements } from "../types";
import { telechargerFichier } from "./reglages";

const PAR_PAGE = 50;

export function pageHistorique(conteneur: HTMLElement, _p: Parametres): () => void {
  const filtres = { q: "", type: "", depuis: "", jusqua: "" };
  let decalage = 0;
  let total = 0;

  const recherche = h("input", { type: "search", placeholder: t("historique.rechercher"), "aria-label": t("historique.rechercher") });
  const type = liste(
    [
      { valeur: "", libelle: t("historique.tous_types") },
      { valeur: "entree", libelle: t("mouvement.entree") },
      { valeur: "sortie", libelle: t("mouvement.sortie") },
      { valeur: "inventaire", libelle: t("mouvement.inventaire") },
      { valeur: "transfert", libelle: t("mouvement.transfert") },
    ],
    "",
    { "aria-label": t("historique.type") },
  );
  const depuis = h("input", { type: "date", "aria-label": t("historique.depuis"), title: t("historique.depuis") });
  const jusqua = h("input", { type: "date", "aria-label": t("historique.jusqua"), title: t("historique.jusqua") });
  const listeMvts = h("div", { class: "liste-mouvements" });
  const compteur = h("p", { class: "discret petit" });
  const plus = h("button", { class: "btn", hidden: true }, t("historique.charger_plus"));

  const parametres = () => ({
    q: filtres.q,
    type: filtres.type,
    // Les dates saisies sont locales ; le serveur stocke en UTC : conversion.
    depuis: filtres.depuis ? new Date(`${filtres.depuis}T00:00:00`).toISOString() : "",
    jusqua: filtres.jusqua ? new Date(`${filtres.jusqua}T23:59:59.999`).toISOString() : "",
  });

  const correspond = (m: Mouvement) => {
    if (filtres.type && m.type !== filtres.type) return false;
    if (filtres.depuis || filtres.jusqua) return false; // période passée : pas d'ajout en direct
    if (filtres.q) {
      const q = filtres.q.toLowerCase();
      return [m.produit_nom, m.produit_code, m.note, m.utilisateur_nom].some((s) => s.toLowerCase().includes(q));
    }
    return true;
  };

  const charger = async (suite = false) => {
    try {
      if (!suite) decalage = 0;
      const page = await api<PageMouvements>("GET", `/mouvements${requete({ ...parametres(), limite: PAR_PAGE, decalage })}`);
      total = page.total;
      const lignes = page.mouvements.map((m) => ligneMouvement(m));
      if (suite) lignes.forEach((l) => listeMvts.appendChild(l));
      else remplacer(listeMvts, lignes.length ? lignes : vide(t("historique.vide")));
      decalage += page.mouvements.length;
      plus.hidden = decalage >= total;
      remplacer(compteur, t("historique.n_mouvements", { n: total }));
    } catch (e) {
      toastErreur(e);
    }
  };
  plus.addEventListener("click", () => void charger(true));

  const appliquer = () => void charger();
  recherche.addEventListener("input", differer(() => {
    filtres.q = recherche.value.trim();
    appliquer();
  }));
  type.addEventListener("change", () => {
    filtres.type = type.value;
    appliquer();
  });
  depuis.addEventListener("change", () => {
    filtres.depuis = depuis.value;
    appliquer();
  });
  jusqua.addEventListener("change", () => {
    filtres.jusqua = jusqua.value;
    appliquer();
  });

  const exporter = h("button", { class: "btn" }, icone("telecharger"), t("historique.exporter"));
  exporter.addEventListener("click", () => void telechargerFichier(exporter, `/export-mouvements.csv${requete({ ...parametres(), limite: 100000 })}`, "scantock-mouvements.csv"));

  conteneur.appendChild(
    h(
      "div",
      { class: "page" },
      h("div", { class: "entete-page" }, h("h1", null, t("nav.historique")), h("div", { class: "actions-page" }, exporter)),
      h("div", { class: "filtres" }, recherche, type, depuis, jusqua),
      compteur,
      h("div", { class: "carte" }, listeMvts, plus),
    ),
  );
  chargement(listeMvts);
  void charger();

  // Nouveaux mouvements en direct, ajoutés en tête avec une animation.
  const desabonnements = [
    bus.on("ws:mouvement", (m) => {
      const mvt = m as Mouvement;
      if (!correspond(mvt)) return;
      listeMvts.querySelector(".vide")?.remove();
      const l = ligneMouvement(mvt);
      l.classList.add("nouveau");
      listeMvts.prepend(l);
      total++;
      decalage++;
      remplacer(compteur, t("historique.n_mouvements", { n: total }));
    }),
    bus.on("ws:recharger", appliquer),
  ];
  return () => desabonnements.forEach((d) => d());
}
