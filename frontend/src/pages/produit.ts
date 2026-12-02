// Fiche produit : détails, photo, mouvements, historique, modification, suppression.
// Route `produit/nouveau?code=…` : création.

import { api, apiFichier, chargerImage, ErreurApi, requete } from "../api";
import { chargement, ficheProduit, formulaireProduit, ligneMouvement, panneauMouvement, vide } from "../composants";
import { confirmer, h, icone, occupe, remplacer, toast, toastErreur } from "../dom";
import { bus, devise, peut, suiviPrix } from "../etat";
import { dateHeure, montant, nombre, t } from "../i18n";
import type { Parametres } from "../main";
import { allerA, retour } from "../navigation";
import type { PageMouvements, Produit } from "../types";

/** Réduit une image (photo de téléphone) avant envoi : 1280 px max, JPEG. */
export async function reduireImage(fichier: File, cote = 1280, qualite = 0.85): Promise<Blob> {
  const bitmap = await createImageBitmap(fichier).catch(() => null);
  if (!bitmap) return fichier;
  const echelle = Math.min(1, cote / Math.max(bitmap.width, bitmap.height));
  const canvas = document.createElement("canvas");
  canvas.width = Math.round(bitmap.width * echelle);
  canvas.height = Math.round(bitmap.height * echelle);
  canvas.getContext("2d")?.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
  return new Promise((resoudre) => canvas.toBlob((b) => resoudre(b ?? fichier), "image/jpeg", qualite));
}

export function pageProduit(conteneur: HTMLElement, params: Parametres): () => void {
  const id = params.chemin[1];
  const page = h("div", { class: "page" });
  conteneur.appendChild(page);

  // ---------------------------------------------------------- Création
  if (id === "nouveau") {
    if (!peut("utilisateur")) {
      remplacer(page, h("p", null, t("mouvement.lecture_seule")));
      return () => undefined;
    }
    remplacer(
      page,
      h("div", { class: "entete-page" }, h("button", { class: "btn-icone", "aria-label": t("commun.retour"), on: { click: () => retour("stock") } }, icone("retour")), h("h1", null, t("produit.nouveau"))),
      h(
        "div",
        { class: "carte" },
        formulaireProduit(null, { code: params.requete.get("code") ?? undefined }, (p) => allerA(`produit/${p.id}`), () => retour("stock")),
      ),
    );
    return () => undefined;
  }

  // ---------------------------------------------------------- Fiche
  const produitId = Number(id);
  let produit: Produit | null = null;
  let modeEdition = false;
  const zoneFiche = h("div");
  const zoneHistorique = h("div", { class: "liste-mouvements" });

  const chargerHistorique = async () => {
    try {
      const page = await api<PageMouvements>("GET", `/produits/${produitId}/mouvements${requete({ limite: 50 })}`);
      remplacer(zoneHistorique, page.mouvements.length ? page.mouvements.map((m) => ligneMouvement(m, false)) : vide(t("produit.aucun_mouvement")));
    } catch (e) {
      toastErreur(e);
    }
  };

  const zonePhoto = (p: Produit): HTMLElement => {
    const entree = h("input", { type: "file", accept: "image/*", capture: "environment", hidden: true });
    const bouton = h("button", { class: "btn btn-petit", type: "button", on: { click: () => entree.click() } }, icone("photo"), p.photo ? t("produit.changer_photo") : t("produit.ajouter_photo"));
    entree.addEventListener("change", () => {
      const f = entree.files?.[0];
      if (!f) return;
      void occupe(bouton, async () => {
        const blob = await reduireImage(f);
        const maj = await apiFichier<Produit>("POST", `/produits/${p.id}/photo`, blob, blob.type || "image/jpeg");
        toast(t("produit.photo_ok"), "succes");
        afficher(maj);
      });
    });
    const retirer = p.photo
      ? h(
          "button",
          {
            class: "btn btn-petit",
            type: "button",
            on: {
              click: async (e) => {
                if (!(await confirmer(t("produit.retirer_photo_confirmer")))) return;
                await occupe(e.currentTarget as HTMLButtonElement, async () => afficher(await api<Produit>("DELETE", `/produits/${p.id}/photo`)));
              },
            },
          },
          t("produit.retirer_photo"),
        )
      : null;
    return h(
      "div",
      { class: "zone-photo" },
      p.photo ? chargerImage(h("img", { class: "photo-grande", alt: p.nom }), `/photos/${encodeURIComponent(p.photo)}`, true) : null,
      peut("utilisateur") ? h("div", { class: "ligne" }, bouton, retirer, entree) : null,
    );
  };

  const details = (p: Produit): HTMLElement => {
    const lignes: [string, string][] = [
      [t("produit.code"), p.code],
      ...(p.codes.length > 1 ? ([[t("produit.codes_secondaires"), p.codes.filter((c) => c !== p.code).join(", ")]] as [string, string][]) : []),
      [t("produit.categorie"), p.categorie_nom ?? "—"],
      [t("produit.emplacement"), p.emplacement_nom ?? "—"],
      [t("produit.seuil_min"), `${nombre(p.seuil_min)} ${p.unite}`],
      ...(suiviPrix()
        ? ([
            [t("produit.prix_achat", { devise: devise() }), p.prix_achat === null ? "—" : montant(p.prix_achat, devise())],
            [t("produit.valeur_stock"), p.prix_achat === null ? "—" : montant(p.prix_achat * p.quantite, devise())],
          ] as [string, string][])
        : []),
      ...p.champs.map((c) => [c.cle, c.valeur] as [string, string]),
      [t("produit.cree_le"), dateHeure(p.cree_le)],
      [t("produit.modifie_le"), dateHeure(p.modifie_le)],
    ];
    return h(
      "div",
      null,
      p.description ? h("p", { class: "description" }, p.description) : null,
      h("dl", { class: "details" }, lignes.map(([k, v]) => [h("dt", null, k), h("dd", null, v)])),
    );
  };

  const afficher = (p: Produit) => {
    produit = p;
    if (modeEdition) return;
    document.title = `${p.nom} · Scantock`;
    remplacer(
      zoneFiche,
      h(
        "div",
        { class: "colonnes" },
        h(
          "section",
          { class: "carte" },
          ficheProduit(p, false),
          panneauMouvement(p, afficher),
        ),
        h(
          "section",
          { class: "carte" },
          h("h2", null, t("produit.informations")),
          zonePhoto(p),
          details(p),
          h(
            "div",
            { class: "actions" },
            h("button", { class: "btn", on: { click: () => allerA(`etiquettes?ids=${p.id}`) } }, icone("etiquette"), t("produit.imprimer_etiquette")),
            peut("utilisateur") ? h("button", { class: "btn", on: { click: () => editer(p) } }, icone("modifier"), t("commun.modifier")) : null,
            peut("utilisateur")
              ? h(
                  "button",
                  {
                    class: "btn btn-danger",
                    on: {
                      click: async (e) => {
                        if (!(await confirmer(t("produit.supprimer_confirmer", { nom: p.nom }), t("commun.supprimer"), true))) return;
                        await occupe(e.currentTarget as HTMLButtonElement, async () => {
                          await api("DELETE", `/produits/${p.id}`);
                          toast(t("produit.supprime"), "succes");
                          allerA("stock");
                        });
                      },
                    },
                  },
                  icone("supprimer"),
                  t("commun.supprimer"),
                )
              : null,
          ),
        ),
      ),
    );
  };

  const editer = (p: Produit) => {
    modeEdition = true;
    remplacer(
      zoneFiche,
      h(
        "div",
        { class: "carte" },
        h("h2", null, t("produit.modifier")),
        formulaireProduit(
          p,
          {},
          (maj) => {
            modeEdition = false;
            afficher(maj);
          },
          () => {
            modeEdition = false;
            if (produit) afficher(produit);
          },
        ),
      ),
    );
  };

  remplacer(
    page,
    h("div", { class: "entete-page" }, h("button", { class: "btn-icone", "aria-label": t("commun.retour"), on: { click: () => retour("stock") } }, icone("retour")), h("h1", null, t("nav.produit"))),
    zoneFiche,
    h("section", { class: "carte" }, h("h2", null, t("produit.historique")), zoneHistorique),
  );
  chargement(zoneFiche);

  api<Produit>("GET", `/produits/${produitId}`)
    .then((p) => {
      afficher(p);
      void chargerHistorique();
    })
    .catch((e) => {
      if (e instanceof ErreurApi && e.statut === 404) remplacer(zoneFiche, vide(t("produit.introuvable")));
      else toastErreur(e);
    });

  // Temps réel : mises à jour venant des autres appareils.
  const desabonnements = [
    bus.on("ws:produit", (p) => {
      const maj = p as Produit;
      if (maj.id !== produitId) return;
      const actif = document.activeElement;
      // Ne pas effacer une saisie en cours dans le panneau.
      if (actif && zoneFiche.contains(actif) && ["INPUT", "TEXTAREA", "SELECT"].includes(actif.tagName)) {
        produit = maj;
        return;
      }
      afficher(maj);
    }),
    bus.on("ws:mouvement", (m) => {
      if ((m as { produit_id: number | null }).produit_id === produitId) void chargerHistorique();
    }),
    bus.on("ws:produit_supprime", (d) => {
      if ((d as { id: number }).id === produitId) {
        modeEdition = false;
        remplacer(zoneFiche, vide(t("produit.supprime_ailleurs")));
      }
    }),
  ];
  return () => desabonnements.forEach((d) => d());
}
