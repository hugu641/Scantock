// Conseils : prévisions de consommation et conseils de l'assistant IA (facultatif).

import { api } from "../api";
import { chargement } from "../composants";
import { differer, h, remplacer } from "../dom";
import { bus, ecrireLocal, lireLocal, peut } from "../etat";
import { t } from "../i18n";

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

function nombre(n: number): string {
  return new Intl.NumberFormat("fr-FR", { maximumFractionDigits: 2 }).format(n);
}

interface Memo {
  texte: string;
  date: string;
}

function lireMemo(): Memo | null {
  try {
    return JSON.parse(lireLocal("ia:dernier") ?? "null") as Memo | null;
  } catch {
    return null;
  }
}

export function pageConseils(conteneur: HTMLElement): () => void {
  const previsions = h("div", { class: "previsions" });
  const conseils = h("div", { class: "conseils-ia", hidden: true });
  const boutonIa = h("button", { class: "btn btn-primaire", type: "button" }, t("ia.demander"));

  const afficher = (texte: string, date?: string, erreur = false) => {
    conseils.hidden = false;
    conseils.className = erreur ? "conseils-ia erreur" : "conseils-ia";
    remplacer(conseils, date ? h("div", { class: "discret petit" }, t("ia.analyse_du", { date })) : null, h("div", { class: "conseils-texte" }, texte));
  };
  const memo = lireMemo();
  if (memo) afficher(memo.texte, memo.date);

  boutonIa.addEventListener("click", async () => {
    boutonIa.setAttribute("disabled", "");
    conseils.hidden = false;
    conseils.className = "conseils-ia attente";
    conseils.textContent = t("ia.reflexion");
    try {
      const r = await api<{ conseils: string }>("POST", "/ia/conseils");
      const date = new Date().toLocaleString("fr-FR", { dateStyle: "long", timeStyle: "short" });
      ecrireLocal("ia:dernier", JSON.stringify({ texte: r.conseils, date }));
      afficher(r.conseils, date);
    } catch (e) {
      afficher(e instanceof Error ? e.message : String(e), undefined, true);
    } finally {
      boutonIa.removeAttribute("disabled");
    }
  });

  const charger = async () => {
    try {
      const toutes = await api<Prevision[]>("GET", "/previsions");
      const liste = toutes.filter((p) => p.niveau !== "ok" && p.jours_restants !== null);
      remplacer(
        previsions,
        liste.length
          ? h(
              "div",
              { class: "liste-previsions" },
              liste.slice(0, 30).map((p) =>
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
            )
          : h("p", { class: "discret" }, t("ia.rien_a_surveiller")),
      );
    } catch {
      remplacer(previsions, h("p", { class: "discret" }, t("ia.previsions_indisponibles")));
    }
  };

  conteneur.appendChild(
    h(
      "div",
      { class: "page" },
      h("div", { class: "entete-page" }, h("h1", null, t("nav.conseils"))),
      h("p", { class: "discret petit" }, t("ia.page_aide")),
      h("h2", { class: "titre-previsions" }, t("ia.assistant")),
      peut("utilisateur") ? h("div", { class: "actions" }, boutonIa) : null,
      conseils,
      h("h2", { class: "titre-previsions" }, t("ia.previsions")),
      h("p", { class: "discret petit" }, t("ia.previsions_aide")),
      previsions,
    ),
  );
  chargement(previsions);
  void charger();

  const recharger = differer(() => void charger(), 500);
  const desabonnements = [bus.on("ws:produit", recharger), bus.on("ws:recharger", recharger)];
  return () => desabonnements.forEach((d) => d());
}
