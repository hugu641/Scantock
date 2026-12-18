// Page « téléphone douchette » : ouverte sur le téléphone en scannant le QR affiché
// sur le PC. Aucune connexion n'est nécessaire : le lien secret autorise uniquement
// l'envoi de codes vers ce PC et la création d'articles au nom de l'utilisateur du PC.
//
// Après chaque scan, l'article s'affiche. S'il est inconnu, le téléphone propose de
// le créer (ici, avec une photo, ou sur le PC) : jamais sur les deux à la fois.

import { api, apiFichier, ErreurApi, urlApi } from "../api";
import { champ, confirmer, fenetre, h, icone, liste, occupe, remplacer, toast, toastErreur } from "../dom";
import { nombre, t } from "../i18n";
import { bip, cameraDisponible, normaliserCode, scannerCamera } from "../scanner";
import type { Categorie, Emplacement, Produit } from "../types";
import { reduireImage } from "./produit";
import { blobDepuisDataUri, type FicheProposee } from "../composants";

interface InfoAppairage {
  utilisateur: string;
  nom_entreprise: string | null;
  peut_creer: boolean;
  /** Nom du poste de scan (lien permanent, sans PC), sinon null. */
  poste: string | null;
}

interface EtatCode {
  code: string;
  produit: Produit | null;
  /** Appareil qui crée l'article : « telephone », « pc » ou rien. */
  creation: "telephone" | "pc" | null;
}

export function pageTelecommande(racine: HTMLElement, jeton: string, categorieId?: number): void {
  const chemin = `/scan-distant/${encodeURIComponent(jeton)}`;
  const zone = h("div", { class: "carte carte-etroite telecommande" });
  const resultat = h("div", { class: "resultat-telephone", "aria-live": "polite" });
  let info: InfoAppairage = { utilisateur: "", nom_entreprise: null, peut_creer: false, poste: null };
  /** Vrai : on choisit Ajouter / Retirer sur le téléphone ; faux : le PC applique son action. */
  let choixTelephone = true;
  try {
    choixTelephone = localStorage.getItem("scantock:telephone:choix") !== "pc";
  } catch {
    /* stockage indisponible : valeur par défaut */
  }
  /** Arrête le suivi en cours (attente d'une création sur le PC, mise à jour du stock). */
  let arreterSuivi: (() => void) | null = null;
  remplacer(racine, h("div", { class: "ecran-centre" }, h("div", null, zone)));

  const stopSuivi = () => {
    arreterSuivi?.();
    arreterSuivi = null;
  };

  /** Interroge régulièrement le serveur au sujet d'un code. */
  const suivre = (code: string, fn: (e: EtatCode) => boolean, intervalle = 1500) => {
    stopSuivi();
    let actif = true;
    const boucle = async () => {
      while (actif) {
        await new Promise((r) => setTimeout(r, intervalle));
        if (!actif) return;
        try {
          if (fn(await api<EtatCode>("GET", `${chemin}/produit?code=${encodeURIComponent(code)}`))) return;
        } catch {
          /* réseau momentanément indisponible : on réessaie */
        }
      }
    };
    void boucle();
    arreterSuivi = () => (actif = false);
  };

  const erreurFatale = (e: unknown) => {
    stopSuivi();
    const expire = e instanceof ErreurApi && e.code === "appairage_expire";
    remplacer(
      zone,
      h("h1", null, expire ? t("telecommande.expire_titre") : t("demarrage.injoignable")),
      h("p", null, e instanceof Error ? e.message : String(e)),
      h("button", { class: "btn btn-primaire btn-large", on: { click: () => window.location.reload() } }, t("commun.reessayer")),
    );
  };

  // ------------------------------------------------------------- Affichages

  /** Fiche visuelle d'un article (photo, nom, code, stock). */
  const ficheArticle = (p: Produit): HTMLElement => {
    const photo = p.photo
      ? h("img", { class: "photo-fiche", alt: "", src: urlApi(`${chemin}/photos/${encodeURIComponent(p.photo)}`) })
      : h("span", { class: "photo-fiche miniature-vide" }, icone("stock"));
    return h(
      "div",
      { class: `fiche-produit${p.stock_bas ? " stock-bas" : ""}` },
      photo,
      h(
        "div",
        { class: "fiche-texte" },
        h("h2", null, p.nom),
        h("div", { class: "discret code" }, p.code),
        p.categorie_nom ? h("div", { class: "petit" }, p.categorie_nom) : null,
        p.emplacement_nom ? h("div", { class: "petit" }, `📍 ${p.emplacement_nom}`) : null,
      ),
      h("div", { class: "fiche-stock" }, h("span", { class: "qte-grande" }, nombre(p.quantite)), h("span", { class: "unite" }, p.unite)),
    );
  };

  /** Fiche de l'article scanné. */
  const afficherProduit = (p: Produit, message?: string) => {
    const avecActions = choixTelephone && info.peut_creer;
    remplacer(
      resultat,
      ficheArticle(p),
      message ? h("p", { class: "message-envoi" }, "✓ ", message) : null,
      avecActions ? actionsStock(p) : null,
      message && cameraDisponible()
        ? h("button", { class: "btn btn-primaire btn-large", on: { click: () => ouvrirCamera() } }, icone("camera"), t("telecommande.scanner_suivant"))
        : null,
    );
  };

  /** Ouvre la caméra ; chaque code lu est envoyé. */
  const ouvrirCamera = () => void scannerCamera({ titre: info.poste ?? t("telecommande.titre"), surCode: (c) => envoyer(c) }).catch(toastErreur);

  /**
   * Quantité + boutons Ajouter / Retirer, appliqués directement depuis le téléphone.
   * `surApplique` : après un mouvement réussi (par défaut, réaffiche la fiche scannée).
   */
  const actionsStock = (p: Produit, surApplique?: (produit: Produit, message: string) => void): HTMLElement => {
    const qte = h("input", {
      type: "number",
      inputmode: "decimal",
      min: "0",
      step: "any",
      class: "qte-saisie",
      "aria-label": t("mouvement.quantite"),
      props: { value: "1" },
    });
    const lire = () => {
      const v = parseFloat(qte.value.replace(",", "."));
      return Number.isFinite(v) && v > 0 ? v : 0;
    };
    const ajuster = (delta: number) => {
      qte.value = String(Math.max(1, Math.round((lire() + delta) * 1000) / 1000));
    };
    const erreur = h("p", { class: "erreur centre", role: "alert" });
    const appliquer = (type: "entree" | "sortie", bouton: HTMLButtonElement) =>
      void occupe(bouton, async () => {
        remplacer(erreur);
        const q = lire();
        if (q <= 0) {
          remplacer(erreur, t("telecommande.quantite_invalide"));
          return;
        }
        try {
          const r = await api<{ produit: Produit }>("POST", `${chemin}/produits/${p.id}/mouvements`, { type, quantite: q });
          bip(true);
          const message = t(type === "entree" ? "telecommande.ajoute" : "telecommande.retire", {
            n: nombre(q),
            stock: nombre(r.produit.quantite),
            unite: r.produit.unite,
          });
          if (surApplique) surApplique(r.produit, message);
          else afficherProduit(r.produit, message);
        } catch (e) {
          // Message affiché dans la fiche (stock insuffisant…), sans masquer les boutons.
          bip(false);
          remplacer(erreur, e instanceof Error ? e.message : String(e));
        }
      });
    const ajouter: HTMLButtonElement = h("button", { class: "btn btn-mouvement btn-entree", type: "button" }, icone("plus"), h("span", null, t("scan.mode_ajouter")));
    const retirer: HTMLButtonElement = h("button", { class: "btn btn-mouvement btn-sortie", type: "button" }, icone("moins"), h("span", null, t("scan.mode_retirer")));
    ajouter.addEventListener("click", () => appliquer("entree", ajouter));
    retirer.addEventListener("click", () => appliquer("sortie", retirer));
    qte.addEventListener("focus", () => qte.select());
    return h(
      "div",
      { class: "actions-telephone" },
      h(
        "div",
        { class: "selecteur-qte" },
        h("button", { class: "btn btn-rond", type: "button", "aria-label": t("mouvement.moins"), on: { click: () => ajuster(-1) } }, icone("moins")),
        qte,
        h("button", { class: "btn btn-rond", type: "button", "aria-label": t("mouvement.plus"), on: { click: () => ajuster(1) } }, icone("plus")),
      ),
      h("div", { class: "boutons-deux" }, retirer, ajouter),
      erreur,
    );
  };

  /** Article inconnu : proposer la création (ici ou sur le PC). */
  const afficherInconnu = (e: EtatCode) => {
    if (e.creation === "pc") return attendrePC(e.code);
    if (e.creation === "telephone") return void formulaire(e.code);
    stopSuivi();
    const oui = h("button", { class: "btn btn-primaire btn-large" }, icone("camera"), t("telecommande.creer_ici"));
    oui.addEventListener("click", () =>
      void occupe(oui, async () => {
        if (await reserver(e.code, "telephone")) void formulaire(e.code);
      }),
    );
    const surPC = h("button", { class: "btn btn-large" }, icone("serveur"), t("telecommande.creer_pc"));
    surPC.addEventListener("click", () =>
      void occupe(surPC, async () => {
        if (await reserver(e.code, "pc")) attendrePC(e.code);
      }),
    );
    remplacer(
      resultat,
      h(
        "div",
        { class: "bandeau-inconnu colonne" },
        h("div", { class: "ligne" }, icone("alerte"), h("div", null, h("strong", null, t("telecommande.inconnu")), h("div", { class: "code" }, e.code))),
        h("p", null, t("telecommande.question_creer")),
      ),
      h(
        "div",
        { class: "boutons-pile" },
        info.peut_creer ? oui : null,
        info.poste ? null : surPC,
        h("button", { class: "btn", on: { click: () => remplacer(resultat) } }, t("telecommande.non")),
      ),
    );
    // Si le PC commence la création entre-temps, on l'affiche.
    suivre(e.code, (maj) => {
      if (maj.produit) {
        afficherProduit(maj.produit, t("telecommande.cree_ailleurs"));
        return true;
      }
      if (maj.creation === "pc") {
        attendrePC(e.code);
        return true;
      }
      return false;
    });
  };

  /**
   * Réserve la création. Renvoie `false` si l'autre appareil a déjà commencé
   * (on affiche alors son avancement).
   */
  const reserver = async (code: string, ou: "telephone" | "pc"): Promise<boolean> => {
    try {
      await api("POST", `${chemin}/creation`, { code, ou });
      return true;
    } catch (err) {
      if (!(err instanceof ErreurApi) || err.statut !== 409) throw err;
      toast(err.message, "info");
      const e = await api<EtatCode>("GET", `${chemin}/produit?code=${encodeURIComponent(code)}`);
      if (e.produit) afficherProduit(e.produit);
      else attendrePC(code);
      return false;
    }
  };

  /** La création se fait sur le PC : on attend l'article. */
  const attendrePC = (code: string) => {
    const annuler = h("button", { class: "btn" }, t("commun.annuler"));
    annuler.addEventListener("click", () =>
      void occupe(annuler, async () => {
        await api("DELETE", `${chemin}/creation?code=${encodeURIComponent(code)}`);
        stopSuivi();
        remplacer(resultat);
      }),
    );
    remplacer(
      resultat,
      h(
        "div",
        { class: "bandeau-attente" },
        h("span", { class: "spinner" }),
        h("div", null, h("strong", null, t("telecommande.attente_pc")), h("div", { class: "code petit" }, code)),
      ),
      h("div", { class: "boutons-pile" }, annuler),
    );
    suivre(code, (e) => {
      if (e.produit) {
        bip(true);
        afficherProduit(e.produit, t("telecommande.cree_sur_pc"));
        return true;
      }
      if (!e.creation) {
        // Le PC a abandonné : on repropose les choix.
        afficherInconnu(e);
        return true;
      }
      return false;
    });
  };

  /** Formulaire de création sur le téléphone, avec photo. */
  const formulaire = async (code: string) => {
    stopSuivi();
    remplacer(resultat, h("p", { class: "centre" }, h("span", { class: "spinner" }), t("commun.chargement")));
    let ref: { categories: Categorie[]; emplacements: Emplacement[]; unites: string | null };
    try {
      ref = await api("GET", `${chemin}/referentiels`);
    } catch (e) {
      toastErreur(e);
      return;
    }
    let unites: string[] = ["pièce"];
    try {
      const u = JSON.parse(ref.unites ?? "[]");
      if (Array.isArray(u) && u.length) unites = u.map(String);
    } catch {
      /* unités par défaut */
    }
    const nom = h("input", { type: "text", maxlength: "200", required: true, autocomplete: "off" });
    const categorie = liste([{ valeur: "", libelle: t("produit.aucune") }, ...ref.categories.map((c) => ({ valeur: String(c.id), libelle: c.nom }))], "");
    const emplacement = liste([{ valeur: "", libelle: t("produit.aucun") }, ...ref.emplacements.map((e) => ({ valeur: String(e.id), libelle: e.nom }))], "");
    const unite = liste(unites.map((u) => ({ valeur: u, libelle: u })), unites[0]);
    const quantite = h("input", { type: "number", inputmode: "decimal", min: "0", step: "any", props: { value: "1" } });
    const seuil = h("input", { type: "number", inputmode: "decimal", min: "0", step: "any", props: { value: "0" } });

    // Photo prise avec l'appareil photo du téléphone.
    let photo: Blob | null = null;
    const apercu = h("div", { class: "apercu-photo" });
    const entreePhoto = h("input", { type: "file", accept: "image/*", capture: "environment", hidden: true });
    const boutonPhoto = h("button", { class: "btn btn-large", type: "button", on: { click: () => entreePhoto.click() } }, icone("camera"), t("telecommande.prendre_photo"));
    entreePhoto.addEventListener("change", async () => {
      const f = entreePhoto.files?.[0];
      if (!f) return;
      photo = await reduireImage(f);
      vignettes.querySelectorAll(".choisie").forEach((x) => x.classList.remove("choisie"));
      const url = URL.createObjectURL(photo);
      remplacer(apercu, h("img", { src: url, alt: "", class: "photo-grande" }));
      remplacer(boutonPhoto, icone("camera"), t("telecommande.reprendre_photo"));
    });

    // Recherche automatique du code (bases ouvertes, Internet, IA) : pré-remplit tout.
    const suggestion = h("p", { class: "suggestion-code petit" }, t("produit.recherche_en_cours"));
    const vignettes = h("div", { class: "vignettes-web", hidden: true });
    void api<FicheProposee>("POST", `${chemin}/fiche`, { reference: code })
      .then((f) => {
        if (!f.nom && !f.images.length && !f.categorie) {
          suggestion.classList.add("introuvable");
          suggestion.textContent = t("produit.fiche_rien");
          return;
        }
        if (f.nom && !nom.value) nom.value = f.nom;
        const cat = f.categorie ? ref.categories.find((c) => c.nom.toLowerCase() === f.categorie?.toLowerCase()) : undefined;
        if (cat && !categorie.value) categorie.value = String(cat.id);
        if (f.unite && unites.includes(f.unite)) unite.value = f.unite;
        suggestion.textContent = t("produit.fiche_trouvee", { sources: f.sources.join(", ") || "Internet" });
        if (f.images.length) {
          const boutons: HTMLButtonElement[] = [];
          const choisir = (b: HTMLButtonElement, donnees: string | null) => {
            boutons.forEach((x) => x.classList.toggle("choisie", x === b));
            photo = donnees ? blobDepuisDataUri(donnees) : null;
            if (donnees) remplacer(apercu);
          };
          const aucune = h("button", { class: "vignette-web aucune", type: "button" }, t("produit.aucune_photo"));
          aucune.addEventListener("click", () => choisir(aucune, null));
          boutons.push(aucune);
          for (const img of f.images) {
            const b = h("button", { class: "vignette-web", type: "button", title: img.source }, h("img", { src: img.donnees, alt: "" }), h("span", null, img.source));
            b.addEventListener("click", () => choisir(b, img.donnees));
            boutons.push(b);
          }
          remplacer(vignettes, boutons);
          vignettes.hidden = false;
          if (!photo) choisir(boutons[1], f.images[0].donnees);
        }
      })
      .catch(() => {
        suggestion.hidden = true;
      });

    const creer = h("button", { class: "btn btn-primaire btn-large", type: "submit" }, t("produit.creer"));
    const annuler = h("button", { class: "btn", type: "button" }, t("commun.annuler"));
    annuler.addEventListener("click", () =>
      void occupe(annuler, async () => {
        await api("DELETE", `${chemin}/creation?code=${encodeURIComponent(code)}`);
        remplacer(resultat);
      }),
    );
    const nombreOu = (s: string, d: number) => {
      const v = parseFloat(s.replace(",", "."));
      return Number.isFinite(v) && v >= 0 ? v : d;
    };
    remplacer(
      resultat,
      h(
        "form",
        {
          class: "formulaire",
          on: {
            submit: (ev) => {
              ev.preventDefault();
              void occupe(creer, async () => {
                let p: Produit;
                try {
                  p = await api<Produit>("POST", `${chemin}/produits`, {
                    code,
                    nom: nom.value,
                    categorie_id: categorie.value ? Number(categorie.value) : null,
                    emplacement_id: emplacement.value ? Number(emplacement.value) : null,
                    unite: unite.value,
                    quantite: nombreOu(quantite.value, 0),
                    seuil_min: nombreOu(seuil.value, 0),
                  });
                } catch (e) {
                  // Même nom qu'un article existant : on ajoute plutôt ce code à cet article.
                  if (!(e instanceof ErreurApi) || e.code !== "nom_existant" || !e.produitId) throw e;
                  const ok = await confirmer(`${e.message} ${t("produit.doublon_ajouter_code", { code })}`, t("produit.doublon_ajouter"));
                  if (!ok) return;
                  const existant = await api<Produit>("POST", `${chemin}/produits/${e.produitId}/codes`, { code });
                  bip(true);
                  afficherProduit(existant, t("produit.doublon_code_ajoute", { code, nom: existant.nom }));
                  return;
                }
                if (photo) {
                  try {
                    p = await apiFichier<Produit>("POST", `${chemin}/produits/${p.id}/photo`, photo, photo.type || "image/jpeg");
                  } catch (e) {
                    toastErreur(e);
                  }
                }
                bip(true);
                afficherProduit(p, t("telecommande.cree"));
              });
            },
          },
        },
        h("h2", null, t("scan.creer_produit")),
        h("div", { class: "code discret" }, code),
        suggestion,
        vignettes,
        apercu,
        boutonPhoto,
        entreePhoto,
        champ(t("produit.nom"), nom),
        champ(t("produit.categorie"), categorie),
        champ(t("produit.emplacement"), emplacement),
        h("div", { class: "grille-2" }, champ(t("produit.quantite_initiale"), quantite), champ(t("produit.unite"), unite)),
        champ(t("produit.seuil_min"), seuil, t("produit.seuil_aide")),
        creer,
        h("div", { class: "actions" }, annuler),
      ),
    );
    nom.focus();
  };

  // -------------------------------------------------------------- Envoi

  /** Envoie un code au PC puis affiche le résultat sur le téléphone. */
  const envoyer = async (brut: string): Promise<void> => {
    const code = normaliserCode(brut);
    if (!code) return;
    stopSuivi();
    let e: EtatCode;
    try {
      e = await api<EtatCode>("POST", `${chemin}/code`, { code, appliquer: !(choixTelephone && info.peut_creer) });
    } catch (err) {
      bip(false);
      if (err instanceof ErreurApi && err.code === "appairage_expire") return erreurFatale(err);
      throw err;
    }
    if (e.produit && choixTelephone && info.peut_creer) {
      // L'utilisateur choisit Ajouter / Retirer sur la fiche.
      afficherProduit(e.produit);
    } else if (e.produit) {
      afficherProduit(e.produit, t("telecommande.envoye_pc"));
      // Le PC applique son action (ajout, retrait…) : on affiche le stock à jour.
      const avant = e.produit.quantite;
      suivre(
        code,
        (maj) => {
          if (maj.produit && maj.produit.quantite !== avant) {
            afficherProduit(maj.produit, t("telecommande.stock_a_jour"));
            return true;
          }
          return false;
        },
        800,
      );
      setTimeout(() => stopSuivi(), 6000);
    } else {
      bip(false);
      afficherInconnu(e);
    }
  };

  const saisieManuelle = () => {
    const champCode = h("input", { type: "text", autocomplete: "off", autocapitalize: "characters", enterkeyhint: "send" });
    const ok = h("button", { class: "btn btn-primaire", type: "submit" }, t("telecommande.envoyer"));
    const f = fenetre(
      t("telecommande.saisie_titre"),
      h(
        "form",
        {
          on: {
            submit: (ev) => {
              ev.preventDefault();
              void occupe(ok, async () => {
                await envoyer(champCode.value);
                f.fermer();
              });
            },
          },
        },
        champ(t("telecommande.saisie"), champCode),
        h("div", { class: "actions" }, ok),
      ),
    );
    champCode.focus();
  };

  /** Case : choisir l'action sur le téléphone, ou laisser le PC appliquer la sienne. */
  const caseChoix = (): HTMLElement => {
    const c = h("input", { type: "checkbox", props: { checked: choixTelephone } });
    c.addEventListener("change", () => {
      choixTelephone = c.checked;
      try {
        localStorage.setItem("scantock:telephone:choix", choixTelephone ? "telephone" : "pc");
      } catch {
        /* stockage indisponible */
      }
      remplacer(resultat);
    });
    return h("label", { class: "case choix-telephone" }, c, h("span", null, t("telecommande.choix_ici"), h("br"), h("small", { class: "discret" }, t("telecommande.choix_ici_aide"))));
  };

  // -------------------------------------------------- Vue par catégorie (QR de catégorie)

  let produitsCat: Produit[] = [];
  let categorieNom = "";

  /** En-tête commun à la vue catégorie (nom de l'entreprise / poste + catégorie). */
  const enteteCategorie = (): HTMLElement =>
    h(
      "div",
      { class: "entete-telephone" },
      h("span", { class: "logo-defaut" }, icone("stock")),
      h(
        "div",
        null,
        h("strong", null, categorieNom || t("telecommande.categorie")),
        h("div", { class: "petit discret" }, info.poste ?? info.nom_entreprise ?? "Scantock"),
      ),
    );

  /** Article choisi dans la liste : fiche + ajouter / retirer, avec retour à la liste. */
  const ouvrirArticleCategorie = (p: Produit, message?: string) => {
    const i = produitsCat.findIndex((x) => x.id === p.id);
    if (i >= 0) produitsCat[i] = p;
    const retour = h(
      "button",
      { class: "btn btn-large", on: { click: () => afficherListeCategorie() } },
      icone("retour"),
      t("telecommande.retour_liste"),
    );
    remplacer(
      zone,
      enteteCategorie(),
      retour,
      ficheArticle(p),
      message ? h("p", { class: "message-envoi" }, "✓ ", message) : null,
      info.peut_creer ? actionsStock(p, (np, msg) => ouvrirArticleCategorie(np, msg)) : null,
    );
  };

  /** Liste des articles de la catégorie, avec recherche. */
  const afficherListeCategorie = (garderRecherche = "") => {
    const recherche = h("input", {
      type: "search",
      class: "recherche-categorie",
      placeholder: t("telecommande.rechercher"),
      autocomplete: "off",
      props: { value: garderRecherche },
    });
    const liste = h("div", { class: "liste-articles-tel" });
    const dessiner = () => {
      const q = recherche.value.trim().toLowerCase();
      const vus = q
        ? produitsCat.filter((p) => p.nom.toLowerCase().includes(q) || p.code.toLowerCase().includes(q) || (p.codes ?? []).some((c) => c.toLowerCase().includes(q)))
        : produitsCat;
      remplacer(
        liste,
        vus.length
          ? vus.map((p) => {
              const ligne = h(
                "button",
                { class: `article-tel${p.stock_bas ? " stock-bas" : ""}`, type: "button", on: { click: () => ouvrirArticleCategorie(p) } },
                p.photo
                  ? h("img", { class: "vignette-tel", alt: "", src: urlApi(`${chemin}/photos/${encodeURIComponent(p.photo)}`) })
                  : h("span", { class: "vignette-tel vide" }, icone("stock")),
                h("span", { class: "article-tel-nom" }, h("strong", null, p.nom), h("span", { class: "code petit discret" }, p.code)),
                h("span", { class: "article-tel-stock" }, h("span", { class: "qte" }, nombre(p.quantite)), h("span", { class: "unite petit" }, p.unite)),
              );
              return ligne;
            })
          : h("p", { class: "centre discret" }, t("telecommande.categorie_vide")),
      );
    };
    recherche.addEventListener("input", dessiner);
    remplacer(
      zone,
      enteteCategorie(),
      h("p", { class: "petit discret centre" }, t("telecommande.toucher_article")),
      recherche,
      liste,
    );
    dessiner();
  };

  const chargerCategorie = () => {
    remplacer(zone, h("p", { class: "centre" }, h("span", { class: "spinner" }), t("commun.chargement")));
    api<{ categorie: { nom: string } | null; produits: Produit[] }>("GET", `${chemin}/categorie/${categorieId}/produits`)
      .then((r) => {
        categorieNom = r.categorie?.nom ?? "";
        produitsCat = r.produits;
        afficherListeCategorie();
      })
      .catch(erreurFatale);
  };

  const afficherAccueil = () => {
    const camera = cameraDisponible();
    remplacer(
      zone,
      h(
        "div",
        { class: "entete-telephone" },
        h("span", { class: "logo-defaut" }, icone("scanner")),
        h(
          "div",
          null,
          h("strong", null, info.poste ?? (info.nom_entreprise || "Scantock")),
          h("div", { class: "petit discret" }, info.poste ? t("telecommande.poste", { entreprise: info.nom_entreprise || "Scantock", nom: info.utilisateur }) : t("telecommande.relie", { nom: info.utilisateur })),
        ),
      ),
      camera
        ? h(
            "button",
            { class: "btn btn-primaire btn-geant", on: { click: ouvrirCamera } },
            icone("camera"),
            t("telecommande.scanner"),
          )
        : h("p", { class: "avertissement" }, t("scan.https_requis")),
      h("button", { class: "btn btn-large", on: { click: saisieManuelle } }, icone("modifier"), t("telecommande.saisie_manuelle")),
      info.peut_creer && !info.poste ? caseChoix() : null,
      resultat,
    );
  };

  remplacer(zone, h("p", { class: "centre" }, h("span", { class: "spinner" }), t("commun.chargement")));
  api<InfoAppairage>("GET", chemin)
    .then((i) => {
      info = i;
      // QR de catégorie : on affiche directement la liste des articles de la catégorie.
      if (categorieId !== undefined) {
        if (info.poste) choixTelephone = true;
        chargerCategorie();
        return;
      }
      // Poste de scan : pas de PC, on choisit toujours l'action sur le téléphone,
      // et la caméra s'ouvre tout de suite (QR scanné → article scanné).
      if (info.poste) choixTelephone = true;
      afficherAccueil();
      if (info.poste && info.peut_creer && cameraDisponible()) ouvrirCamera();
    })
    .catch(erreurFatale);
}
