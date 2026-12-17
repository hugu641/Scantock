// Assistant d'import : Excel, LibreOffice, CSV, Google Sheets, mais aussi Word, PDF,
// texte et photos (lus par l'IA si elle est configurée).
// Le serveur analyse le fichier et propose le rôle de chaque colonne ; l'utilisateur
// vérifie l'aperçu, corrige si besoin (ou demande à l'IA de relire, de ranger par
// catégorie), puis importe.

import { api, apiFichier } from "../api";
import { champ, confirmer, h, icone, liste, occupe, remplacer, toast } from "../dom";
import { etat, peut, suiviPrix } from "../etat";
import { nombre, t } from "../i18n";
import type { Parametres } from "../main";
import { allerA } from "../navigation";
import type { RapportImport } from "../types";
import { reduireImage } from "./produit";

/** Nom de la feuille produite par l'IA (voir le serveur). */
const FEUILLE_IA = "✨ Lu par l'IA";

/** L'administrateur a configuré l'assistant IA. */
const iaActive = () => !!(etat.reglages.ia_url && etat.reglages.ia_modele);

/** Fichier que l'IA lira (document mis en page ou photo). */
const estDocument = (f: File) => /\.(pdf|docx?|odt|jpe?g|png|webp|heic)$/i.test(f.name) || f.type.startsWith("image/");

type Role =
  | "code"
  | "code_secondaire"
  | "nom"
  | "description"
  | "categorie"
  | "emplacement"
  | "quantite"
  | "unite"
  | "seuil_min"
  | "prix_achat"
  | "champ"
  | "ignorer";

const ROLES: Role[] = [
  "nom",
  "code",
  "code_secondaire",
  "quantite",
  "unite",
  "categorie",
  "emplacement",
  "seuil_min",
  "prix_achat",
  "description",
  "champ",
  "ignorer",
];

interface Colonne {
  index: number;
  lettre: string;
  titre: string;
  role: Role;
  confiance: number;
  explication: string;
  exemples: string[];
}

interface Article {
  code: string | null;
  nom: string;
  categorie: string | null;
  emplacement: string | null;
  unite: string | null;
  quantite: number | null;
  prix: number | null;
  seuil: number | null;
  existant: boolean;
}

interface Proposition {
  jeton: string;
  nom_fichier: string;
  feuilles: { nom: string; lignes: number }[];
  feuille: number;
  analyse: {
    ligne_titres: number | null;
    colonnes: Colonne[];
    nb_articles: number;
    lignes_ignorees: number;
    mode_suggere: "remplacer" | "ajouter";
    avertissements: string[];
  };
  apercu: Article[];
  nb_nouveaux: number;
  nb_existants: number;
  debut_feuille: string[][];
  note_ia?: string | null;
  document?: boolean;
  classes?: number;
}

export function pageImport(conteneur: HTMLElement, _p: Parametres): void {
  const page = h("div", { class: "page page-import" });
  conteneur.appendChild(page);
  if (!peut("utilisateur")) {
    remplacer(page, h("p", null, t("mouvement.lecture_seule")));
    return;
  }

  // ---------------------------------------------------------- Étape 1 : source
  const choisirSource = () => {
    const entree = h("input", { type: "file", accept: ".xlsx,.xlsm,.xls,.xlsb,.ods,.csv,.tsv,.txt,.pdf,.docx,.doc,.odt,.jpg,.jpeg,.png,.webp,image/*", hidden: true });
    const zone = h(
      "button",
      { class: "zone-depot", type: "button", on: { click: () => entree.click() } },
      icone("envoyer", "icone grande"),
      h("strong", null, t("import.deposer")),
      h("span", { class: "discret petit" }, t("import.formats")),
    );
    const envoyer = (f: File) =>
      void occupe(null, async () => {
        const parIa = estDocument(f) && iaActive();
        remplacer(page, entetePage(), h("div", { class: "carte" }, h("p", { class: "centre" }, h("span", { class: "spinner" }), t(parIa ? "import.lecture_ia_en_cours" : "import.analyse_en_cours"))));
        try {
          // Photo : réduite (mais assez grande pour rester lisible par l'IA).
          const contenu: Blob = f.type.startsWith("image/") ? await reduireImage(f, 2200, 0.9) : f;
          const nom = f.type.startsWith("image/") ? f.name.replace(/\.\w+$/, "") + ".jpg" : f.name;
          afficher(await apiFichier<Proposition>("POST", `/import/fichier?nom=${encodeURIComponent(nom)}`, contenu, "application/octet-stream"));
        } catch (e) {
          choisirSource();
          throw e;
        } finally {
          entree.value = "";
        }
      });
    entree.addEventListener("change", () => {
      const f = entree.files?.[0];
      if (f) envoyer(f);
    });
    // Glisser-déposer.
    zone.addEventListener("dragover", (e) => {
      e.preventDefault();
      zone.classList.add("survol");
    });
    zone.addEventListener("dragleave", () => zone.classList.remove("survol"));
    zone.addEventListener("drop", (e) => {
      e.preventDefault();
      zone.classList.remove("survol");
      const f = e.dataTransfer?.files?.[0];
      if (f) envoyer(f);
    });

    const lien = h("input", { type: "url", placeholder: "https://docs.google.com/spreadsheets/d/…", autocomplete: "off" });
    const analyserLien = h("button", { class: "btn btn-primaire", type: "submit" }, t("import.analyser"));
    const formLien = h(
      "form",
      {
        on: {
          submit: (e) => {
            e.preventDefault();
            void occupe(analyserLien, async () => afficher(await api<Proposition>("POST", "/import/lien", { url: lien.value })));
          },
        },
      },
      champ(t("import.lien_google"), lien, t("import.lien_aide")),
      h("div", { class: "actions gauche" }, analyserLien),
    );
    remplacer(
      page,
      entetePage(),
      h("p", { class: "discret" }, t("import.intro")),
      h(
        "div",
        { class: "colonnes" },
        h("section", { class: "carte" }, h("h2", null, icone("envoyer"), t("import.depuis_fichier")), zone, entree),
        h("section", { class: "carte" }, h("h2", null, icone("wifi"), t("import.depuis_google")), formLien),
      ),
    );
  };

  const entetePage = () =>
    h(
      "div",
      { class: "entete-page" },
      h("button", { class: "btn-icone", "aria-label": t("commun.retour"), on: { click: () => allerA("stock") } }, icone("retour")),
      h("h1", null, t("import.titre")),
    );

  // ------------------------------------------------- Étape 2 : proposition
  let prop: Proposition;
  let ligneTitres: number | undefined; // undefined = automatique, -1 = aucune
  let roles: Role[] | undefined; // undefined = ceux de l'analyse
  let mode: "remplacer" | "ajouter" = "remplacer";

  const reanalyser = (bouton: HTMLElement | null = null) =>
    void occupe(bouton as HTMLButtonElement | null, async () => {
      afficher(
        await api<Proposition>("POST", "/import/analyser", {
          jeton: prop.jeton,
          feuille: prop.feuille,
          ligne_titres: ligneTitres,
          roles,
        }),
        false,
      );
    });

  const afficher = (p: Proposition, nouvelle = true) => {
    prop = p;
    if (nouvelle) {
      mode = p.analyse.mode_suggere;
      ligneTitres = undefined;
      roles = undefined;
    }
    const a = p.analyse;

    // Feuille et ligne des titres.
    const choixFeuille =
      p.feuilles.length > 1
        ? liste(
            p.feuilles.map((f, i) => ({ valeur: String(i), libelle: `${f.nom} (${f.lignes} lignes)` })),
            String(p.feuille),
          )
        : null;
    choixFeuille?.addEventListener("change", () => {
      prop.feuille = Number(choixFeuille.value);
      ligneTitres = undefined;
      roles = undefined;
      reanalyser();
    });
    const resumeLigne = (i: number) => (p.debut_feuille[i] ?? []).filter(Boolean).slice(0, 4).join(" · ");
    const choixTitres = liste(
      [
        { valeur: "auto", libelle: t("import.titres_auto", { n: a.ligne_titres === null ? "—" : a.ligne_titres + 1 }) },
        { valeur: "-1", libelle: t("import.titres_aucune") },
        ...p.debut_feuille.map((_, i) => ({ valeur: String(i), libelle: `${t("import.ligne", { n: i + 1 })} : ${resumeLigne(i).slice(0, 60)}` })),
      ],
      ligneTitres === undefined ? "auto" : String(ligneTitres),
    );
    choixTitres.addEventListener("change", () => {
      ligneTitres = choixTitres.value === "auto" ? undefined : Number(choixTitres.value);
      roles = undefined;
      reanalyser();
    });

    // Colonnes : rôle proposé, confiance, explication, exemples.
    const colonnes = h(
      "div",
      { class: "liste-colonnes" },
      a.colonnes.map((c) => {
        const choix = liste(
          ROLES.map((r) => ({ valeur: r, libelle: t(`import.role_${r}`) })),
          c.role,
          { "aria-label": t("import.role_de", { col: c.lettre }) },
        );
        choix.addEventListener("change", () => {
          roles = a.colonnes.map((x) => x.role);
          roles[c.index] = choix.value as Role;
          reanalyser();
        });
        const niveau = c.role === "ignorer" ? "neutre" : c.confiance >= 75 ? "haute" : c.confiance >= 50 ? "moyenne" : "basse";
        return h(
          "div",
          { class: `ligne-colonne role-${c.role}` },
          h(
            "div",
            { class: "colonne-source" },
            h("span", { class: "lettre-colonne" }, c.lettre),
            h("strong", null, c.titre || t("import.sans_titre")),
            h("span", { class: "discret petit exemples" }, c.exemples.join(" · ") || "—"),
          ),
          h(
            "div",
            { class: "colonne-role" },
            choix,
            h("span", { class: `confiance ${niveau}`, title: t("import.confiance") }, c.role === "ignorer" ? "" : `${c.confiance} %`),
            h("span", { class: "discret petit" }, c.explication),
          ),
        );
      }),
    );

    // Signification des quantités.
    const radio = (v: "remplacer" | "ajouter", libelle: string, aide: string) => {
      const r = h("input", { type: "radio", name: "mode-import", props: { checked: mode === v } });
      r.addEventListener("change", () => (mode = v));
      return h("label", { class: "case choix-mode-import" }, r, h("span", null, h("strong", null, libelle), h("br"), h("small", { class: "discret" }, aide)));
    };

    // Aperçu.
    const prix = suiviPrix();
    const apercu = h(
      "div",
      { class: "tableau-defilant" },
      h(
        "table",
        { class: "tableau-apercu" },
        h(
          "thead",
          null,
          h(
            "tr",
            null,
            h("th", null, ""),
            h("th", null, t("produit.nom")),
            h("th", null, t("produit.code")),
            h("th", null, t("mouvement.quantite")),
            h("th", null, t("produit.categorie")),
            h("th", null, t("produit.emplacement")),
            prix ? h("th", null, t("import.role_prix_achat")) : null,
          ),
        ),
        h(
          "tbody",
          null,
          p.apercu.map((l) =>
            h(
              "tr",
              null,
              h("td", null, h("span", { class: `badge-import ${l.existant ? "existant" : "nouveau"}` }, l.existant ? t("import.existant") : t("import.nouveau"))),
              h("td", null, l.nom || h("em", { class: "discret" }, t("import.nom_conserve"))),
              h("td", { class: "code" }, l.code ?? "—"),
              h("td", null, l.quantite === null ? "—" : `${nombre(l.quantite)} ${l.unite ?? ""}`),
              h("td", null, l.categorie ?? "—"),
              h("td", null, l.emplacement ?? "—"),
              prix ? h("td", null, l.prix === null ? "—" : nombre(l.prix, 2)) : null,
            ),
          ),
        ),
      ),
    );

    // Coups de pouce de l'IA : relire le fichier, ranger par catégorie.
    const luParIa = p.feuilles[p.feuille]?.nom === FEUILLE_IA;
    const lireIa = h("button", { class: "btn", type: "button", title: t("import.bouton_lire_ia_aide") }, t("import.bouton_lire_ia"));
    lireIa.addEventListener("click", () =>
      void occupe(lireIa, async () => {
        afficher(await api<Proposition>("POST", "/import/ia", { jeton: p.jeton, feuille: p.feuille }));
      }),
    );
    const categoriesIa = h("button", { class: "btn", type: "button", title: t("import.bouton_categories_ia_aide") }, t("import.bouton_categories_ia"));
    categoriesIa.addEventListener("click", () =>
      void occupe(categoriesIa, async () => {
        const r = await api<Proposition>("POST", "/import/categories", {
          jeton: p.jeton,
          feuille: p.feuille,
          ligne_titres: ligneTitres,
          roles: a.colonnes.map((c) => c.role),
        });
        roles = r.analyse.colonnes.map((c) => c.role);
        afficher(r, false);
        toast(t("import.categories_ia_ok", { n: r.classes ?? 0 }), "succes", 6000);
      }),
    );
    const actionsIa = iaActive()
      ? h(
          "div",
          { class: "actions gauche actions-ia" },
          luParIa ? null : lireIa,
          a.colonnes.some((c) => c.role === "nom") ? categoriesIa : null,
        )
      : null;

    const importer = h(
      "button",
      { class: "btn btn-primaire btn-large", disabled: a.nb_articles === 0 },
      icone("envoyer"),
      t("import.importer", { n: a.nb_articles }),
    );
    importer.addEventListener("click", () =>
      void occupe(importer, async () => {
        const msg = t(mode === "ajouter" ? "import.confirmer_ajouter" : "import.confirmer_remplacer", { n: a.nb_articles, nouveaux: p.nb_nouveaux, existants: p.nb_existants });
        if (!(await confirmer(msg, t("import.importer", { n: a.nb_articles })))) return;
        const r = await api<RapportImport>("POST", "/import/appliquer", {
          jeton: p.jeton,
          feuille: p.feuille,
          ligne_titres: ligneTitres ?? (a.ligne_titres === null ? -1 : a.ligne_titres),
          roles: a.colonnes.map((c) => c.role),
          mode,
        });
        afficherRapport(r);
      }),
    );

    remplacer(
      page,
      entetePage(),
      h(
        "section",
        { class: "carte resume-import" },
        h("h2", null, icone("inventaire"), p.nom_fichier),
        h(
          "p",
          { class: "resume-chiffres" },
          h("strong", null, t("import.n_articles", { n: a.nb_articles })),
          " — ",
          t("import.nouveaux_existants", { nouveaux: p.nb_nouveaux, existants: p.nb_existants }),
          a.lignes_ignorees ? h("span", { class: "discret" }, ` · ${t("import.lignes_ignorees", { n: a.lignes_ignorees })}`) : null,
        ),
        luParIa ? h("p", { class: "note-ia" }, t("import.lu_par_ia")) : null,
        p.note_ia ? h("p", { class: "avertissement" }, t("import.note_ia", { erreur: p.note_ia })) : null,
        p.document && !iaActive() ? h("p", { class: "note-ia" }, t("import.astuce_ia")) : null,
        a.avertissements.length ? h("ul", { class: "avertissement" }, a.avertissements.map((x) => h("li", null, x))) : null,
        h("div", { class: "grille-2" }, choixFeuille ? champ(t("import.feuille"), choixFeuille) : null, champ(t("import.ligne_titres"), choixTitres)),
        actionsIa,
      ),
      h("section", { class: "carte" }, h("h2", null, t("import.colonnes")), h("p", { class: "discret petit" }, t("import.colonnes_aide")), colonnes),
      h(
        "section",
        { class: "carte" },
        h("h2", null, t("import.quantites")),
        radio("remplacer", t("import.mode_remplacer"), t("import.mode_remplacer_aide")),
        radio("ajouter", t("import.mode_ajouter"), t("import.mode_ajouter_aide")),
        h("p", { class: "discret petit" }, t(mode === p.analyse.mode_suggere ? "import.mode_devine" : "import.mode_choisi")),
      ),
      h(
        "section",
        { class: "carte" },
        h("h2", null, t("import.apercu", { n: p.apercu.length, total: a.nb_articles })),
        apercu,
        h("div", { class: "actions" }, h("button", { class: "btn", on: { click: choisirSource } }, t("import.autre_fichier")), importer),
      ),
    );
  };

  const afficherRapport = (r: RapportImport) => {
    remplacer(
      page,
      entetePage(),
      h(
        "section",
        { class: "carte carte-moyenne" },
        h("h2", null, "✓ ", t("import.termine")),
        h("p", null, t("import.rapport", { crees: r.crees, modifies: r.modifies })),
        r.erreurs.length
          ? h("div", null, h("p", { class: "erreur" }, t("reglages.import_erreurs", { n: r.erreurs.length })), h("ul", { class: "liste-erreurs" }, r.erreurs.slice(0, 200).map((e) => h("li", null, e))))
          : null,
        h(
          "div",
          { class: "actions" },
          h("button", { class: "btn", on: { click: choisirSource } }, t("import.autre_fichier")),
          h("button", { class: "btn btn-primaire", on: { click: () => allerA("stock") } }, t("import.voir_stock")),
        ),
      ),
    );
  };

  choisirSource();
}
