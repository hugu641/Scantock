// Liste du stock : recherche, filtres, tri ; produits sous le seuil mis en avant.

import { api, requete } from "../api";
import { boutonLien, carteProduit, chargement, vide } from "../composants";
import { differer, h, liste, remplacer, toastErreur } from "../dom";
import { bus, ecrireLocal, etat, lireLocal, peut, suiviPrix } from "../etat";
import { t } from "../i18n";
import type { Parametres } from "../main";
import type { Produit } from "../types";

export function pageStock(conteneur: HTMLElement, params: Parametres): () => void {
  const filtres = {
    q: params.requete.get("q") ?? "",
    categorie_id: params.requete.get("categorie_id") ?? "",
    emplacement_id: params.requete.get("emplacement_id") ?? "",
    stock_bas: params.requete.get("stock_bas") === "1",
    tri: lireLocal("stock:tri") ?? "nom",
  };

  const recherche = h("input", {
    type: "search",
    "data-tuto": "recherche",
    placeholder: t("stock.rechercher"),
    "aria-label": t("stock.rechercher"),
    "data-scan": "1",
    props: { value: filtres.q },
  });
  const categorie = liste(
    [{ valeur: "", libelle: t("stock.toutes_categories") }, ...etat.categories.map((c) => ({ valeur: String(c.id), libelle: c.nom }))],
    filtres.categorie_id,
    { "aria-label": t("produit.categorie") },
  );
  const emplacement = liste(
    [{ valeur: "", libelle: t("stock.tous_emplacements") }, ...etat.emplacements.map((e) => ({ valeur: String(e.id), libelle: e.nom }))],
    filtres.emplacement_id,
    { "aria-label": t("produit.emplacement") },
  );
  const tri = liste(
    [
      { valeur: "nom", libelle: t("stock.tri_nom") },
      { valeur: "quantite", libelle: t("stock.tri_quantite") },
      { valeur: "modifie_le:desc", libelle: t("stock.tri_recent") },
      ...(suiviPrix() ? [{ valeur: "valeur:desc", libelle: t("stock.tri_valeur") }] : []),
      { valeur: "code", libelle: t("stock.tri_code") },
      { valeur: "emplacement", libelle: t("stock.tri_emplacement") },
    ],
    filtres.tri,
    { "aria-label": t("stock.trier") },
  );
  const stockBas = h("input", { type: "checkbox", props: { checked: filtres.stock_bas } });
  const resultats = h("div", { class: "liste-produits" });
  const compteur = h("p", { class: "discret petit" });

  let generation = 0;
  const charger = async () => {
    const g = ++generation;
    const [colonne, ordre] = filtres.tri.split(":");
    try {
      const produits = await api<Produit[]>(
        "GET",
        `/produits${requete({
          q: filtres.q,
          categorie_id: filtres.categorie_id,
          emplacement_id: filtres.emplacement_id,
          stock_bas: filtres.stock_bas,
          tri: colonne,
          ordre: ordre ?? "asc",
        })}`,
      );
      if (g !== generation) return; // réponse obsolète
      // Les produits sous le seuil sont remontés en tête (sauf tri explicite par quantité).
      if (colonne === "nom") produits.sort((a, b) => Number(b.stock_bas) - Number(a.stock_bas));
      remplacer(compteur, t("stock.n_produits", { n: produits.length }));
      if (!produits.length) {
        remplacer(
          resultats,
          vide(
            filtres.q || filtres.categorie_id || filtres.emplacement_id || filtres.stock_bas ? t("stock.aucun_resultat") : t("stock.vide"),
            peut("utilisateur") ? boutonLien(t("import.bouton"), "import", "envoyer") : null,
            peut("utilisateur") ? boutonLien(t("stock.nouveau"), "produit/nouveau", "plus", "btn btn-primaire") : null,
          ),
        );
      } else {
        remplacer(resultats, produits.map(carteProduit));
      }
    } catch (e) {
      toastErreur(e);
    }
  };

  const majUrl = () => {
    const r = requete({
      q: filtres.q,
      categorie_id: filtres.categorie_id,
      emplacement_id: filtres.emplacement_id,
      stock_bas: filtres.stock_bas ? "1" : "",
    });
    history.replaceState(null, "", `#/stock${r}`);
  };
  const appliquer = () => {
    majUrl();
    void charger();
  };
  recherche.addEventListener("input", differer(() => {
    filtres.q = recherche.value.trim();
    appliquer();
  }, 250));
  categorie.addEventListener("change", () => {
    filtres.categorie_id = categorie.value;
    appliquer();
  });
  emplacement.addEventListener("change", () => {
    filtres.emplacement_id = emplacement.value;
    appliquer();
  });
  tri.addEventListener("change", () => {
    filtres.tri = tri.value;
    ecrireLocal("stock:tri", tri.value);
    appliquer();
  });
  stockBas.addEventListener("change", () => {
    filtres.stock_bas = stockBas.checked;
    appliquer();
  });

  conteneur.appendChild(
    h(
      "div",
      { class: "page" },
      h(
        "div",
        { class: "entete-page" },
        h("h1", null, t("nav.stock")),
        h(
          "div",
          { class: "actions-page" },
          peut("utilisateur") ? boutonLien(t("livraison.bouton"), "livraison", "livraison") : null,
          peut("utilisateur") ? marquer(boutonLien(t("import.bouton"), "import", "envoyer"), "importer") : null,
          peut("utilisateur") ? marquer(boutonLien(t("stock.nouveau"), "produit/nouveau", "plus", "btn btn-primaire"), "nouveau-produit") : null,
        ),
      ),
      h(
        "div",
        { class: "filtres" },
        recherche,
        categorie,
        emplacement,
        tri,
        h("label", { class: "case" }, stockBas, t("stock.stock_bas_seulement")),
      ),
      compteur,
      resultats,
    ),
  );
  chargement(resultats);
  void charger();

  // Mise à jour en direct.
  const recharger = differer(() => void charger(), 300);
  const desabonnements = [
    bus.on("ws:produit", recharger),
    bus.on("ws:produit_supprime", recharger),
    bus.on("ws:recharger", recharger),
  ];
  return () => desabonnements.forEach((d) => d());
}

/** Repère utilisé par le tutoriel interactif. */
function marquer<T extends HTMLElement>(el: T, tuto: string): T {
  el.dataset.tuto = tuto;
  return el;
}
