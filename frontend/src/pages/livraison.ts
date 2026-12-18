// Bons de livraison : photo (ou PDF, Word…) lue par l'IA. Chaque ligne est rapprochée
// d'un article du stock (code, référence fournisseur, nom) ; l'utilisateur vérifie, puis
// tout entre en stock en un clic (les articles manquants sont créés).

import { api, apiFichier, ErreurApi } from "../api";
import { champ, h, icone, liste, occupe, remplacer, toast } from "../dom";
import { chargerReferentiels, etat, peut } from "../etat";
import { nombre, t } from "../i18n";
import type { Parametres } from "../main";
import { allerA } from "../navigation";
import type { Produit } from "../types";
import { reduireImage } from "./produit";

interface Correspondance {
  id: number;
  nom: string;
  code: string;
  quantite: number;
  unite: string;
  par: "code" | "reference" | "nom" | "ia";
}

interface LigneBon {
  reference: string;
  code_barres: string;
  nom: string;
  description: string;
  quantite: number;
  unite: string;
  categorie: string;
  prix: number | null;
  frais: boolean;
  correspondance: Correspondance | null;
}

interface Bon {
  fournisseur: string;
  numero: string;
  date: string;
  lignes: LigneBon[];
}

interface Resultat {
  crees: number;
  entrees: number;
  erreurs: string[];
  produits: number[];
}

const iaActive = () => !!(etat.reglages.ia_url && etat.reglages.ia_modele);

export function pageLivraison(conteneur: HTMLElement, _params: Parametres): void {
  const page = h("div", { class: "page page-livraison" });
  conteneur.appendChild(page);
  const entete = () => h("div", { class: "entete-page" }, h("h1", null, t("livraison.titre")));
  if (!peut("utilisateur")) {
    remplacer(page, entete(), h("p", null, t("mouvement.lecture_seule")));
    return;
  }

  // ---------------------------------------------------------- 1. Photo du bon
  const choisir = () => {
    const photo = h("input", { type: "file", accept: "image/*", capture: "environment", hidden: true });
    const fichier = h("input", { type: "file", accept: ".pdf,.docx,.odt,.txt,.xlsx,.ods,.csv,.jpg,.jpeg,.png,.webp,image/*", hidden: true });
    const zone = h(
      "button",
      { class: "zone-depot", type: "button", on: { click: () => fichier.click() } },
      icone("envoyer", "icone grande"),
      h("strong", null, t("livraison.deposer")),
      h("span", { class: "discret petit" }, t("livraison.formats")),
    );
    for (const entree of [photo, fichier]) {
      entree.addEventListener("change", () => {
        const f = entree.files?.[0];
        entree.value = "";
        if (f) lire(f);
      });
    }
    zone.addEventListener("dragover", (e) => {
      e.preventDefault();
      zone.classList.add("survol");
    });
    zone.addEventListener("dragleave", () => zone.classList.remove("survol"));
    zone.addEventListener("drop", (e) => {
      e.preventDefault();
      zone.classList.remove("survol");
      const f = e.dataTransfer?.files?.[0];
      if (f) lire(f);
    });
    remplacer(
      page,
      entete(),
      h("p", { class: "discret" }, t("livraison.intro")),
      iaActive()
        ? null
        : h(
            "p",
            { class: "avertissement" },
            t("livraison.ia_requise"),
            " ",
            peut("admin") ? h("a", { href: "#/reglages" }, t("livraison.configurer_ia")) : null,
          ),
      h(
        "section",
        { class: "carte" },
        h(
          "button",
          { class: "btn btn-primaire btn-large photo-bon", type: "button", on: { click: () => photo.click() } },
          icone("camera"),
          t("livraison.photographier"),
        ),
        zone,
        photo,
        fichier,
      ),
    );
  };

  const lire = (f: File) =>
    void occupe(null, async () => {
      remplacer(page, entete(), h("div", { class: "carte" }, h("p", { class: "centre" }, h("span", { class: "spinner" }), t("livraison.lecture"))));
      try {
        const image = f.type.startsWith("image/");
        const contenu: Blob = image ? await reduireImage(f, 2200, 0.9) : f;
        const nom = image ? f.name.replace(/\.\w+$/, "") + ".jpg" : f.name;
        const [bon, produits] = await Promise.all([
          apiFichier<Bon>("POST", `/livraison/lire?nom=${encodeURIComponent(nom)}`, contenu, "application/octet-stream"),
          api<Produit[]>("GET", "/produits"),
        ]);
        verifier(bon, produits);
      } catch (e) {
        choisir();
        if (e instanceof ErreurApi && e.code === "ia_absente" && peut("admin")) {
          toast(e.message, "erreur");
          return;
        }
        throw e;
      }
    });

  // ---------------------------------------------------------- 2. Vérification
  const verifier = (bon: Bon, produits: Produit[]) => {
    const tries = [...produits].sort((a, b) => a.nom.localeCompare(b.nom, "fr"));
    const fournisseur = h("input", { type: "text", value: bon.fournisseur, maxlength: "200" });
    const numero = h("input", { type: "text", value: bon.numero, maxlength: "100" });
    const listeCategories = h("datalist", { id: "categories-bon" }, etat.categories.map((c) => h("option", { value: c.nom })));

    const lignes = bon.lignes.map((l) => {
      const inclure = h("input", { type: "checkbox", props: { checked: !l.frais } });
      const quantite = h("input", { type: "number", min: "0", step: "any", value: String(l.quantite), class: "quantite-bon" });
      const options = [
        ...(l.correspondance ? [{ valeur: String(l.correspondance.id), libelle: `✓ ${l.correspondance.nom}` }] : []),
        { valeur: "nouveau", libelle: t("livraison.creer") },
        ...tries.filter((p) => p.id !== l.correspondance?.id).map((p) => ({ valeur: String(p.id), libelle: p.nom })),
      ];
      const destination = liste(options, l.correspondance ? String(l.correspondance.id) : "nouveau");
      const nom = h("input", { type: "text", value: l.nom, maxlength: "200" });
      const categorie = h("input", { type: "text", value: l.categorie, list: "categories-bon", maxlength: "80" });
      const unite = h("input", { type: "text", value: l.unite, maxlength: "20" });
      const detailsNouveau = h(
        "div",
        { class: "nouvel-article" },
        champ(t("produit.nom"), nom),
        h("div", { class: "ligne" }, champ(t("produit.categorie"), categorie), champ(t("produit.unite"), unite)),
      );
      const etatLigne = h("p", { class: "etat-ligne petit" });
      const carte = h(
        "div",
        { class: `ligne-bon${l.frais ? " frais" : ""}` },
        h(
          "div",
          { class: "entete-ligne-bon" },
          h("label", { class: "case" }, inclure),
          h(
            "div",
            { class: "titre-ligne-bon" },
            h("strong", null, l.nom),
            h(
              "span",
              { class: "discret petit" },
              [l.reference && `${t("livraison.reference")} ${l.reference}`, l.code_barres, l.description, l.frais ? t("livraison.frais") : ""].filter(Boolean).join(" · "),
            ),
          ),
          h("div", { class: "qte-ligne-bon" }, quantite, h("span", { class: "discret" }, l.unite)),
        ),
        h("div", { class: "destination-bon" }, destination, etatLigne),
        detailsNouveau,
      );
      const maj = () => {
        const actif = inclure.checked;
        carte.classList.toggle("exclue", !actif);
        const nouveau = destination.value === "nouveau";
        detailsNouveau.hidden = !actif || !nouveau;
        destination.disabled = !actif;
        quantite.disabled = !actif;
        const q = Number(quantite.value) || 0;
        if (!actif) {
          etatLigne.textContent = t("livraison.ignoree");
        } else if (nouveau) {
          etatLigne.textContent = t("livraison.sera_cree", { q: nombre(q) });
        } else {
          const p = produits.find((x) => String(x.id) === destination.value);
          const par = l.correspondance && String(l.correspondance.id) === destination.value ? t(`livraison.par_${l.correspondance.par}`) : "";
          etatLigne.textContent = p
            ? `${t("livraison.stock_apres", { avant: nombre(p.quantite), apres: nombre(p.quantite + q), unite: p.unite })}${par ? ` · ${par}` : ""}`
            : "";
        }
        etatLigne.classList.toggle("nouveau", actif && nouveau);
        etatLigne.classList.toggle("a-verifier", actif && !nouveau && l.correspondance?.par === "ia" && String(l.correspondance.id) === destination.value);
        majResume();
      };
      for (const el of [inclure, destination, quantite]) el.addEventListener("input", maj);
      inclure.addEventListener("change", maj);
      destination.addEventListener("change", maj);
      return { l, inclure, quantite, destination, nom, categorie, unite, carte, maj };
    });

    const resume = h("p", { class: "resume-bon" });
    const valider = h("button", { class: "btn btn-primaire btn-large", type: "button" }, icone("ok"), t("livraison.valider"));
    function majResume() {
      const actives = lignes.filter((x) => x.inclure.checked);
      const nouveaux = actives.filter((x) => x.destination.value === "nouveau").length;
      resume.textContent = t("livraison.resume", { n: actives.length, existants: actives.length - nouveaux, nouveaux });
      valider.disabled = actives.length === 0;
    }

    valider.addEventListener("click", () =>
      void occupe(valider, async () => {
        const choisies = lignes.filter((x) => x.inclure.checked);
        for (const x of choisies) {
          if (x.destination.value === "nouveau" && !x.nom.value.trim()) {
            x.nom.focus();
            throw new Error(t("livraison.nom_requis"));
          }
        }
        const r = await api<Resultat>("POST", "/livraison/appliquer", {
          fournisseur: fournisseur.value.trim(),
          numero: numero.value.trim(),
          lignes: choisies.map((x) =>
            x.destination.value === "nouveau"
              ? {
                  quantite: Number(x.quantite.value) || 0,
                  nouveau: {
                    nom: x.nom.value.trim(),
                    reference: x.l.reference,
                    code_barres: x.l.code_barres,
                    description: x.l.description,
                    unite: x.unite.value.trim(),
                    categorie: x.categorie.value.trim(),
                    prix: x.l.prix,
                  },
                }
              : { quantite: Number(x.quantite.value) || 0, produit_id: Number(x.destination.value) },
          ),
        });
        if (r.crees) await chargerReferentiels();
        termine(r);
      }),
    );

    remplacer(
      page,
      entete(),
      h(
        "section",
        { class: "carte entete-bon" },
        h("div", { class: "ligne" }, champ(t("livraison.fournisseur"), fournisseur), champ(t("livraison.numero"), numero)),
        bon.date ? h("p", { class: "discret petit" }, t("livraison.date", { date: bon.date })) : null,
      ),
      listeCategories,
      h("div", { class: "lignes-bon" }, lignes.map((x) => x.carte)),
      h(
        "div",
        { class: "pied-bon" },
        resume,
        h("div", { class: "actions" }, h("button", { class: "btn", type: "button", on: { click: choisir } }, t("commun.annuler")), valider),
      ),
    );
    lignes.forEach((x) => x.maj());
  };

  // ---------------------------------------------------------- 3. Résultat
  const termine = (r: Resultat) => {
    toast(t("livraison.fait", { n: r.entrees }), r.erreurs.length ? "erreur" : "succes");
    remplacer(
      page,
      entete(),
      h(
        "section",
        { class: "carte resultat-bon" },
        h("h2", null, icone("ok"), t("livraison.fait", { n: r.entrees })),
        r.crees ? h("p", null, t("livraison.crees", { n: r.crees })) : null,
        r.erreurs.length ? h("ul", { class: "erreurs-bon" }, r.erreurs.map((e) => h("li", null, e))) : null,
        h(
          "div",
          { class: "actions gauche" },
          h("button", { class: "btn btn-primaire", type: "button", on: { click: choisir } }, icone("camera"), t("livraison.autre")),
          h("button", { class: "btn", type: "button", on: { click: () => allerA("historique") } }, icone("historique"), t("nav.historique")),
          h("button", { class: "btn", type: "button", on: { click: () => allerA("stock") } }, icone("stock"), t("nav.stock")),
        ),
      ),
    );
  };

  choisir();
}
