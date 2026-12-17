// Articles en manque : tout ce qui est en rupture ou sous le seuil d'alerte,
// avec la quantité à racheter, filtrable et copiable pour passer commande.

import { api, requete } from "../api";
import { carteProduit, chargement, vide } from "../composants";
import { differer, h, liste, remplacer, toast, toastErreur } from "../dom";
import { bus, etat } from "../etat";
import { t } from "../i18n";
import type { Parametres } from "../main";
import type { Produit } from "../types";

/** Quantité manquante pour revenir au seuil (jamais négative). */
function manquant(p: Produit): number {
  return Math.max(0, Math.round((p.seuil_min - p.quantite) * 1000) / 1000);
}

/** « Il manque 3 pièces », ou « Au seuil minimum » quand il ne manque rien pour l'atteindre. */
function texteManque(p: Produit): string {
  const n = manquant(p);
  return n > 0 ? t("manque.il_manque", { n: nombre(n), unite: p.unite }) : t("manque.au_seuil", { seuil: `${nombre(p.seuil_min)} ${p.unite}`.trim() });
}

function nombre(n: number): string {
  return new Intl.NumberFormat("fr-FR", { maximumFractionDigits: 3 }).format(n);
}

export function pageManque(conteneur: HTMLElement, params: Parametres): () => void {
  const filtres = {
    categorie_id: params.requete.get("categorie_id") ?? "",
    emplacement_id: params.requete.get("emplacement_id") ?? "",
  };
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
  const resume = h("div", { class: "manque-resume" });
  const resultats = h("div", { class: "liste-produits" });
  const copier = h("button", { class: "btn", type: "button", hidden: true }, t("manque.copier"));
  let derniers: Produit[] = [];

  let generation = 0;
  const charger = async () => {
    const g = ++generation;
    try {
      const produits = await api<Produit[]>(
        "GET",
        `/produits${requete({ stock_bas: true, categorie_id: filtres.categorie_id, emplacement_id: filtres.emplacement_id, tri: "quantite", ordre: "asc" })}`,
      );
      if (g !== generation) return;
      derniers = produits;
      copier.hidden = !produits.length;
      const ruptures = produits.filter((p) => p.quantite <= 0).length;
      remplacer(
        resume,
        h("div", { class: "manque-chiffre rupture" }, h("strong", null, String(ruptures)), h("span", null, t("manque.ruptures"))),
        h("div", { class: "manque-chiffre bas" }, h("strong", null, String(produits.length - ruptures)), h("span", null, t("manque.stock_bas"))),
      );
      if (!produits.length) {
        remplacer(resultats, vide(t("manque.rien")));
        return;
      }
      remplacer(
        resultats,
        produits.map((p) => {
          const carte = carteProduit(p);
          carte.classList.add("carte-manque");
          carte.appendChild(h("div", { class: "manque-quantite" }, texteManque(p)));
          return carte;
        }),
      );
    } catch (e) {
      toastErreur(e);
    }
  };

  const appliquer = () => {
    history.replaceState(null, "", `#/manque${requete({ categorie_id: filtres.categorie_id, emplacement_id: filtres.emplacement_id })}`);
    void charger();
  };
  categorie.addEventListener("change", () => {
    filtres.categorie_id = categorie.value;
    appliquer();
  });
  emplacement.addEventListener("change", () => {
    filtres.emplacement_id = emplacement.value;
    appliquer();
  });
  copier.addEventListener("click", () => {
    const texte = derniers
      .map((p) => `- ${p.nom} : ${texteManque(p)} (${nombre(p.quantite)} / ${nombre(p.seuil_min)})${p.emplacement_nom ? ` [${p.emplacement_nom}]` : ""}`)
      .join("\n");
    void navigator.clipboard?.writeText(`${t("manque.titre_liste")}\n${texte}`).then(
      () => toast(t("manque.copie"), "succes"),
      () => toast(t("manque.copie_impossible"), "erreur"),
    );
  });

  conteneur.appendChild(
    h(
      "div",
      { class: "page" },
      h("div", { class: "entete-page" }, h("h1", null, t("nav.manque")), h("div", { class: "actions-page" }, copier)),
      h("p", { class: "discret petit" }, t("manque.aide")),
      resume,
      h("div", { class: "filtres" }, categorie, emplacement),
      resultats,
    ),
  );
  chargement(resultats);
  void charger();

  const recharger = differer(() => {
    void charger();
    }, 300);
  const desabonnements = [
    bus.on("ws:produit", recharger),
    bus.on("ws:produit_supprime", recharger),
    bus.on("ws:recharger", recharger),
  ];
  return () => desabonnements.forEach((d) => d());
}
