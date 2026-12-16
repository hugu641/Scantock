// Articles en manque : tout ce qui est en rupture ou sous le seuil d'alerte,
// avec la quantité à racheter, filtrable et copiable pour passer commande.

import { api, requete } from "../api";
import { carteProduit, chargement, vide } from "../composants";
import { differer, h, liste, remplacer, toast, toastErreur } from "../dom";
import { bus, etat, peut } from "../etat";
import { t } from "../i18n";
import type { Parametres } from "../main";
import type { Produit } from "../types";

/** Quantité manquante pour revenir au seuil (jamais négative). */
function manquant(p: Produit): number {
  return Math.max(0, Math.round((p.seuil_min - p.quantite) * 1000) / 1000);
}

function nombre(n: number): string {
  return new Intl.NumberFormat("fr-FR", { maximumFractionDigits: 3 }).format(n);
}

interface Prevision {
  produit_id: number;
  nom: string;
  unite: string;
  emplacement_nom: string | null;
  quantite: number;
  par_jour: number;
  jours_restants: number | null;
  a_racheter: number;
  niveau: "rupture" | "urgent" | "bientot" | "ok";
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
  const previsions = h("div", { class: "previsions" });
  const conseils = h("div", { class: "conseils-ia", hidden: true });
  const boutonIa = h("button", { class: "btn", type: "button" }, t("ia.demander"));
  boutonIa.addEventListener("click", async () => {
    boutonIa.setAttribute("disabled", "");
    conseils.hidden = false;
    conseils.className = "conseils-ia attente";
    conseils.textContent = t("ia.reflexion");
    try {
      const r = await api<{ conseils: string }>("POST", "/ia/conseils");
      conseils.className = "conseils-ia";
      conseils.textContent = r.conseils;
    } catch (e) {
      conseils.className = "conseils-ia erreur";
      conseils.textContent = e instanceof Error ? e.message : String(e);
    } finally {
      boutonIa.removeAttribute("disabled");
    }
  });
  const chargerPrevisions = async () => {
    try {
      const liste = (await api<Prevision[]>("GET", "/previsions")).filter((p) => p.niveau !== "ok" && p.jours_restants !== null);
      remplacer(
        previsions,
        liste.length
          ? [
              h("h2", { class: "titre-previsions" }, t("ia.previsions")),
              h("p", { class: "discret petit" }, t("ia.previsions_aide")),
              h(
                "div",
                { class: "liste-previsions" },
                liste.slice(0, 15).map((p) =>
                  h(
                    "a",
                    { class: `prevision ${p.niveau}`, href: `#/produit/${p.produit_id}` },
                    h("strong", null, p.nom),
                    h(
                      "span",
                      { class: "petit" },
                      p.quantite <= 0
                        ? t("ia.rupture")
                        : t("ia.tient", { jours: Math.max(1, Math.round(p.jours_restants ?? 0)), par_jour: nombre(p.par_jour), unite: p.unite }),
                    ),
                    p.a_racheter > 0 ? h("span", { class: "petit racheter" }, t("ia.racheter", { n: nombre(p.a_racheter), unite: p.unite })) : null,
                  ),
                ),
              ),
            ]
          : null,
      );
    } catch {
      /* les prévisions sont un bonus : pas d'erreur affichée */
    }
  };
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
          carte.appendChild(
            h("div", { class: "manque-quantite" }, t("manque.il_manque", { n: nombre(manquant(p)), unite: p.unite })),
          );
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
      .map((p) => `- ${p.nom} : ${t("manque.il_manque", { n: nombre(manquant(p)), unite: p.unite })} (${nombre(p.quantite)} / ${nombre(p.seuil_min)})${p.emplacement_nom ? ` [${p.emplacement_nom}]` : ""}`)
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
      previsions,
      peut("utilisateur") ? h("div", { class: "actions" }, boutonIa) : null,
      conseils,
    ),
  );
  chargement(resultats);
  void charger();
  void chargerPrevisions();

  const recharger = differer(() => {
    void charger();
    void chargerPrevisions();
  }, 300);
  const desabonnements = [
    bus.on("ws:produit", recharger),
    bus.on("ws:produit_supprime", recharger),
    bus.on("ws:recharger", recharger),
  ];
  return () => desabonnements.forEach((d) => d());
}
