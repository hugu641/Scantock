// Tableau de bord : chiffres clés, alertes de stock et derniers mouvements (en direct).

import { api } from "../api";
import { carteProduit, chargement, ligneMouvement, vide } from "../composants";
import { h, icone, remplacer, toastErreur } from "../dom";
import { bus, devise, etat, peut, suiviPrix } from "../etat";
import { montant, nombre, t } from "../i18n";
import { allerA } from "../navigation";
import { estOrdinateur } from "../appairage";
import type { Parametres } from "../main";
import type { TableauDeBord } from "../types";

function tuile(libelle: string, valeur: string, classe = "", route?: string): HTMLElement {
  const contenu = [h("span", { class: "tuile-valeur" }, valeur), h("span", { class: "tuile-libelle" }, libelle)];
  return route ? h("a", { class: `tuile ${classe}`, href: `#/${route}` }, contenu) : h("div", { class: `tuile ${classe}` }, contenu);
}

export function pageAccueil(conteneur: HTMLElement, _p: Parametres): () => void {
  const zone = h("div");
  conteneur.appendChild(
    h(
      "div",
      { class: "page" },
      h(
        "div",
        { class: "entete-page" },
        h("h1", null, t("accueil.bonjour", { nom: etat.utilisateur?.nom ?? "" })),
      ),
      peut("utilisateur")
        ? h(
            "button",
            { class: "btn btn-primaire btn-geant", "data-tuto": "scanner-accueil", on: { click: () => allerA(estOrdinateur() ? "scanner?telephone=1" : "scanner?camera=1") } },
            icone("scanner"),
            t("accueil.scanner"),
          )
        : null,
      zone,
    ),
  );
  chargement(zone);

  let enCours = false;
  const charger = async () => {
    if (enCours) return;
    enCours = true;
    try {
      const d = await api<TableauDeBord>("GET", "/tableau-de-bord");
      remplacer(
        zone,
        h(
          "div",
          { class: "tuiles", "data-tuto": "tuiles" },
          tuile(t("accueil.articles"), nombre(d.nb_produits), "", "stock"),
          suiviPrix() ? tuile(t("accueil.valeur"), montant(d.valeur_stock, devise())) : null,
          tuile(t("accueil.stock_bas"), nombre(d.nb_stock_bas), d.nb_stock_bas ? "alerte" : "", "stock?stock_bas=1"),
          tuile(t("accueil.ruptures"), nombre(d.nb_ruptures), d.nb_ruptures ? "danger" : ""),
          tuile(t("accueil.mouvements_jour"), nombre(d.mouvements_aujourdhui), "", "historique"),
        ),
        h(
          "div",
          { class: "colonnes" },
          h(
            "section",
            { class: "carte" },
            h("h2", null, icone("alerte"), t("accueil.alertes")),
            d.alertes.length
              ? h("div", { class: "liste-produits compacte" }, d.alertes.map(carteProduit))
              : vide(t("accueil.aucune_alerte")),
          ),
          h(
            "section",
            { class: "carte" },
            h("h2", null, icone("historique"), t("accueil.derniers_mouvements")),
            d.derniers_mouvements.length
              ? h("div", { class: "liste-mouvements" }, d.derniers_mouvements.map((m) => ligneMouvement(m)))
              : vide(t("accueil.aucun_mouvement")),
            h("a", { href: "#/historique", class: "lien" }, t("accueil.tout_historique")),
          ),
        ),
      );
    } catch (e) {
      toastErreur(e);
    } finally {
      enCours = false;
    }
  };
  void charger();

  // Mise à jour en direct (regroupée pour éviter les rafales de requêtes).
  let minuteur: ReturnType<typeof setTimeout> | undefined;
  const planifier = () => {
    clearTimeout(minuteur);
    minuteur = setTimeout(charger, 400);
  };
  const desabonnements = [
    bus.on("ws:mouvement", planifier),
    bus.on("ws:produit", planifier),
    bus.on("ws:produit_supprime", planifier),
    bus.on("ws:recharger", planifier),
    bus.on("reglages", planifier),
  ];
  return () => {
    clearTimeout(minuteur);
    desabonnements.forEach((d) => d());
  };
}
