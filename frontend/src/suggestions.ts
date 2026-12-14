// Suggestions pour le développeur : idées d'ajouts, améliorations, problèmes.
//
// Chacun peut proposer une idée depuis le bouton « Idée » de l'en-tête. Elle est
// enregistrée sur le serveur, qui prévient aussitôt le développeur sur son espace
// ntfy / Discord (variables SCANTOCK_DEV_*). L'administrateur retrouve toutes les
// suggestions dans Réglages et suit leur avancement.

import { api } from "./api";
import { champ, confirmer, fenetre, h, icone, liste, occupe, remplacer } from "./dom";
import { peut } from "./etat";
import { dateHeure, t } from "./i18n";

export type Genre = "idee" | "amelioration" | "probleme";
export type StatutSuggestion = "nouvelle" | "envoyee" | "faite" | "refusee";

export interface Suggestion {
  id: number;
  genre: Genre;
  titre: string;
  description: string;
  auteur_id: number | null;
  auteur: string;
  statut: StatutSuggestion;
  cree_le: string;
}

const GENRES: Genre[] = ["idee", "amelioration", "probleme"];
const STATUTS: StatutSuggestion[] = ["nouvelle", "envoyee", "faite", "refusee"];
const EMOJI: Record<Genre, string> = { idee: "💡", amelioration: "✨", probleme: "🐞" };

/** Formulaire « Proposer une idée ». */
export function ouvrirSuggestion(): void {
  const genre = liste(
    GENRES.map((g) => ({ valeur: g, libelle: `${EMOJI[g]} ${t(`suggestion.genre_${g}`)}` })),
    "idee",
  );
  const titre = h("input", { type: "text", maxlength: "120", required: true, placeholder: t("suggestion.titre_exemple") });
  const description = h("textarea", { rows: "6", maxlength: "5000", placeholder: t("suggestion.description_exemple") });
  const envoyer = h("button", { class: "btn btn-primaire", type: "submit" }, icone("idee"), t("suggestion.envoyer"));
  const formulaire = h(
    "form",
    { class: "formulaire-suggestion" },
    h("p", { class: "discret" }, t("suggestion.intro")),
    champ(t("suggestion.type"), genre),
    champ(t("suggestion.titre"), titre),
    champ(t("suggestion.description"), description, t("suggestion.description_aide")),
    h("div", { class: "actions" }, envoyer),
  );
  const f = fenetre(t("suggestion.fenetre"), formulaire);
  formulaire.addEventListener("submit", (e) => {
    e.preventDefault();
    void occupe(envoyer, async () => {
      await api<Suggestion>("POST", "/suggestions", {
        genre: genre.value,
        titre: titre.value,
        description: description.value,
      });
      remplacer(
        f.corps,
        h(
          "div",
          { class: "merci-suggestion" },
          h("p", { class: "gros" }, "🙏 ", t("suggestion.merci")),
          h("p", null, peut("admin") ? t("suggestion.merci_admin") : t("suggestion.merci_texte")),
          h(
            "div",
            { class: "actions" },
            h("button", { class: "btn btn-primaire", type: "button", on: { click: f.fermer } }, t("commun.fermer")),
          ),
        ),
      );
    });
  });
}

/** Section de Réglages : toutes les suggestions (admin) ou les siennes. */
export function sectionSuggestions(): HTMLElement {
  const admin = peut("admin");
  const zone = h("div", { class: "liste-suggestions" }, t("commun.chargement"));
  const filtre = liste(
    [{ valeur: "", libelle: t("suggestion.toutes") }, ...STATUTS.map((s) => ({ valeur: s, libelle: t(`suggestion.statut_${s}`) }))],
    "",
    { "aria-label": t("suggestion.filtrer") },
  );
  let toutes: Suggestion[] = [];

  const ligne = (s: Suggestion): HTMLElement => {
    const actions: HTMLElement[] = [];
    if (admin) {
      const choix = liste(
        STATUTS.map((x) => ({ valeur: x, libelle: t(`suggestion.statut_${x}`) })),
        s.statut,
        { class: "choix-statut", "aria-label": t("suggestion.statut") },
      );
      choix.addEventListener("change", () =>
        void occupe(null, async () => {
          Object.assign(s, await api<Suggestion>("PUT", `/suggestions/${s.id}`, { statut: choix.value }));
          afficher();
        }),
      );
      actions.push(choix);
    }
    const suppr = h("button", { class: "btn-icone", type: "button", "aria-label": t("commun.supprimer"), title: t("commun.supprimer") }, icone("supprimer"));
    suppr.addEventListener("click", () =>
      void occupe(suppr, async () => {
        if (!(await confirmer(t("suggestion.supprimer_confirmer", { titre: s.titre }), t("commun.supprimer"), true))) return;
        await api("DELETE", `/suggestions/${s.id}`);
        toutes = toutes.filter((x) => x.id !== s.id);
        afficher();
      }),
    );
    actions.push(suppr);
    return h(
      "article",
      { class: `suggestion statut-${s.statut}` },
      h(
        "div",
        { class: "suggestion-tete" },
        h("span", { class: "suggestion-genre", title: t(`suggestion.genre_${s.genre}`) }, EMOJI[s.genre]),
        h("strong", null, s.titre),
        h("span", { class: `badge-statut ${s.statut}` }, t(`suggestion.statut_${s.statut}`)),
      ),
      s.description ? h("p", { class: "suggestion-texte" }, s.description) : null,
      h("div", { class: "discret petit" }, admin ? `${s.auteur || "—"} · ${dateHeure(s.cree_le)}` : dateHeure(s.cree_le)),
      h("div", { class: "suggestion-actions" }, actions),
    );
  };

  const afficher = () => {
    const choisies = toutes.filter((s) => !filtre.value || s.statut === filtre.value);
    remplacer(
      zone,
      choisies.length ? choisies.map(ligne) : h("p", { class: "discret" }, toutes.length ? t("suggestion.aucune_filtre") : t("suggestion.aucune")),
    );
  };
  filtre.addEventListener("change", afficher);

  void api<Suggestion[]>("GET", "/suggestions")
    .then((l) => {
      toutes = l;
      afficher();
    })
    .catch((e) => remplacer(zone, h("p", { class: "erreur" }, String((e as Error)?.message ?? e))));

  const nouvelle = h("button", { class: "btn btn-primaire", type: "button", on: { click: ouvrirSuggestion } }, icone("idee"), t("suggestion.bouton_long"));
  return h(
    "section",
    { class: "carte" },
    h("h2", null, icone("idee"), admin ? t("suggestion.section_admin") : t("suggestion.section")),
    h("p", { class: "discret petit" }, admin ? t("suggestion.section_admin_aide") : t("suggestion.section_aide")),
    h("div", { class: "ligne wrap" }, nouvelle, filtre),
    zone,
  );
}
