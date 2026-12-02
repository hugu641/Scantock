// Page Scanner : lecture d'un code (caméra, scanner USB ou saisie), fiche produit
// et mouvements rapides. Mode rafale pour enchaîner les articles (inventaire rapide).

import { api, ErreurApi } from "../api";
import { ficheProduit, formulaireProduit, panneauMouvement, quantite } from "../composants";
import { fenetre, h, icone, occupe, remplacer, toast, toastErreur } from "../dom";
import { bus, ecrireLocal, lireLocal, peut } from "../etat";
import { nombre, t } from "../i18n";
import type { Parametres } from "../main";
import { bip, cameraDisponible, normaliserCode, scannerCamera } from "../scanner";
import type { Produit } from "../types";

type ActionRafale = "entree" | "sortie" | "comptage";

/** Ligne du mode rafale. */
interface LigneRafale {
  produit: Produit | null;
  code: string;
  compte: number;
  el: HTMLElement;
}

export function pageScanner(conteneur: HTMLElement, params: Parametres): () => void {
  let rafale = lireLocal("scanner:rafale") === "1";
  let action: ActionRafale = (lireLocal("scanner:action") as ActionRafale) || "comptage";
  let produitAffiche: Produit | null = null;
  const lignes = new Map<string, LigneRafale>();

  const saisie = h("input", {
    type: "text",
    class: "saisie-scan",
    "data-scan": "1",
    autocomplete: "off",
    autocapitalize: "off",
    spellcheck: "false",
    enterkeyhint: "search",
    placeholder: t("scan.placeholder"),
    "aria-label": t("scan.placeholder"),
  });
  const resultat = h("div", { class: "resultat-scan", "aria-live": "polite" });
  const zoneRafale = h("div", { class: "zone-rafale" });

  /** Garde le champ focalisé (scanner USB) sauf si l'utilisateur travaille ailleurs. */
  const refocaliser = () => {
    const actif = document.activeElement as HTMLElement | null;
    const ailleurs = actif && actif !== saisie && ["INPUT", "TEXTAREA", "SELECT"].includes(actif.tagName);
    if (!ailleurs && !document.querySelector(".modale-fond, .scan-plein-ecran")) saisie.focus({ preventScroll: true });
  };

  // ---------------------------------------------------------- Mode normal

  const afficherProduit = (p: Produit) => {
    produitAffiche = p;
    remplacer(
      resultat,
      h(
        "div",
        { class: "carte" },
        ficheProduit(p),
        panneauMouvement(p, (maj) => {
          afficherProduit(maj);
          refocaliser();
        }),
      ),
    );
  };

  const afficherInconnu = (code: string) => {
    produitAffiche = null;
    remplacer(
      resultat,
      h(
        "div",
        { class: "carte" },
        h("div", { class: "bandeau-inconnu" }, icone("alerte"), h("div", null, h("strong", null, t("scan.inconnu")), h("div", { class: "code" }, code))),
        peut("utilisateur")
          ? h("div", null, h("h2", null, t("scan.creer_produit")), formulaireProduit(null, { code }, afficherProduit, () => remplacer(resultat)))
          : h("p", { class: "discret" }, t("scan.inconnu_lecture")),
      ),
    );
  };

  /** Cherche un code ; renvoie le produit ou `null` s'il est inconnu. */
  const chercher = async (code: string): Promise<Produit | null> => {
    try {
      return await api<Produit>("GET", `/produits/code/${encodeURIComponent(code)}`);
    } catch (e) {
      if (e instanceof ErreurApi && e.code === "code_inconnu") return null;
      throw e;
    }
  };

  // --------------------------------------------------------- Mode rafale

  const majLigne = (l: LigneRafale) => {
    const p = l.produit;
    if (!p) {
      remplacer(
        l.el,
        h("div", { class: "rafale-texte" }, h("strong", null, t("scan.inconnu")), h("span", { class: "code discret" }, l.code)),
        peut("utilisateur")
          ? h(
              "button",
              {
                class: "btn btn-petit",
                on: {
                  click: () => {
                    const f = fenetre(
                      t("scan.creer_produit"),
                      formulaireProduit(null, { code: l.code, quantite: action === "comptage" ? l.compte : 0 }, (cree) => {
                        f.fermer();
                        lignes.delete(`c${l.code}`);
                        l.produit = cree;
                        // En comptage, le compte devient la quantité initiale (et reste à valider).
                        lignes.set(`p${cree.id}`, l);
                        majLigne(l);
                        majResume();
                      }),
                      { large: true },
                    );
                  },
                },
              },
              t("commun.creer"),
            )
          : null,
      );
      l.el.className = "ligne-rafale inconnu";
      return;
    }
    l.el.className = `ligne-rafale${p.stock_bas ? " stock-bas" : ""}`;
    if (action === "comptage") {
      const champCompte = h("input", {
        type: "number",
        inputmode: "decimal",
        min: "0",
        step: "any",
        class: "qte-saisie petite",
        "aria-label": t("scan.compte"),
        props: { value: String(l.compte) },
      });
      champCompte.addEventListener("change", () => {
        const v = parseFloat(champCompte.value.replace(",", "."));
        l.compte = Number.isFinite(v) && v >= 0 ? v : l.compte;
        majResume();
      });
      remplacer(
        l.el,
        h("div", { class: "rafale-texte" }, h("strong", null, p.nom), h("span", { class: "discret petit" }, t("scan.stock_actuel", { stock: quantite(p.quantite, p.unite) }))),
        champCompte,
      );
    } else {
      remplacer(
        l.el,
        h("div", { class: "rafale-texte" }, h("strong", null, p.nom), h("span", { class: "discret petit" }, t("scan.stock_actuel", { stock: quantite(p.quantite, p.unite) }))),
        h("span", { class: `rafale-total ${action}` }, `${action === "entree" ? "+" : "−"}${nombre(l.compte)}`),
      );
    }
  };

  const boutonValider = h("button", { class: "btn btn-primaire btn-large" }, t("scan.valider_inventaire"));
  const resume = h("div", { class: "resume-rafale" });
  const majResume = () => {
    const n = [...lignes.values()].filter((l) => l.produit).length;
    remplacer(resume, n ? t("scan.n_articles", { n }) : t("scan.rafale_vide"));
    boutonValider.hidden = action !== "comptage" || n === 0;
  };
  boutonValider.addEventListener("click", () =>
    void occupe(boutonValider, async () => {
      const aValider = [...lignes.values()].filter((l) => l.produit);
      let ok = 0;
      for (const l of aValider) {
        try {
          const r = await api<{ produit: Produit }>("POST", `/produits/${l.produit!.id}/mouvements`, {
            type: "inventaire",
            quantite: l.compte,
            note: t("scan.note_inventaire_rapide"),
          });
          l.produit = r.produit;
          ok++;
        } catch (e) {
          toastErreur(`${l.produit!.nom} : ${e instanceof Error ? e.message : e}`);
        }
      }
      toast(t("scan.inventaire_valide", { n: ok }), "succes");
      lignes.clear();
      remplacer(listeRafale);
      majResume();
    }),
  );
  const listeRafale = h("div", { class: "liste-rafale" });

  /** Traite un code en mode rafale ; renvoie un message court pour la caméra. */
  const traiterRafale = async (code: string): Promise<string> => {
    const p = await chercher(code);
    const cle = p ? `p${p.id}` : `c${code}`;
    let l = lignes.get(cle);
    if (!l) {
      l = { produit: p, code, compte: 0, el: h("div", { class: "ligne-rafale" }) };
      lignes.set(cle, l);
    }
    listeRafale.prepend(l.el); // le dernier scanné en haut
    if (!p) {
      l.compte += 1;
      majLigne(l);
      majResume();
      bip(false);
      return `${t("scan.inconnu")} : ${code}`;
    }
    if (action === "comptage") {
      l.compte += 1;
      l.produit = p;
      majLigne(l);
      majResume();
      return `${p.nom} : ${nombre(l.compte)}`;
    }
    if (!peut("utilisateur")) throw new Error(t("mouvement.lecture_seule"));
    const r = await api<{ produit: Produit }>("POST", `/produits/${p.id}/mouvements`, { type: action, quantite: 1 });
    l.compte += 1;
    l.produit = r.produit;
    majLigne(l);
    majResume();
    return `${p.nom} ${action === "entree" ? "+1" : "−1"} → ${quantite(r.produit.quantite, r.produit.unite)}`;
  };

  // ------------------------------------------------------------ Entrées

  const traiter = async (brut: string): Promise<string | void> => {
    const code = normaliserCode(brut);
    if (!code) return;
    saisie.value = "";
    if (rafale) return traiterRafale(code);
    const p = await chercher(code);
    if (p) afficherProduit(p);
    else afficherInconnu(code);
  };

  const lancerCamera = () => {
    void scannerCamera({
      rafale,
      surCode: async (code) => {
        const retour = await traiter(code);
        if (!rafale) refocaliser();
        return retour;
      },
    }).catch(toastErreur);
  };

  saisie.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      void traiter(saisie.value).catch(toastErreur);
    }
  });

  // ------------------------------------------------------------ Contrôles

  const selecteurMode = h(
    "div",
    { class: "segments", role: "tablist" },
    [
      { v: false, l: t("scan.mode_normal") },
      { v: true, l: t("scan.mode_rafale") },
    ].map((o) =>
      h(
        "button",
        {
          class: `segment${rafale === o.v ? " actif" : ""}`,
          role: "tab",
          "aria-selected": String(rafale === o.v),
          on: {
            click: () => {
              rafale = o.v;
              ecrireLocal("scanner:rafale", rafale ? "1" : "0");
              selecteurMode.querySelectorAll(".segment").forEach((b, i) => b.classList.toggle("actif", (i === 1) === rafale));
              majAffichageMode();
              refocaliser();
            },
          },
        },
        o.l,
      ),
    ),
  );

  const selecteurAction = h(
    "div",
    { class: "segments petits" },
    (
      [
        { v: "comptage", l: t("scan.action_comptage") },
        { v: "entree", l: t("scan.action_entree") },
        { v: "sortie", l: t("scan.action_sortie") },
      ] as { v: ActionRafale; l: string }[]
    ).map((o) =>
      h(
        "button",
        {
          class: `segment${action === o.v ? " actif" : ""}`,
          "data-v": o.v,
          on: {
            click: async () => {
              if (lignes.size && action !== o.v) {
                lignes.clear();
                remplacer(listeRafale);
              }
              action = o.v;
              ecrireLocal("scanner:action", action);
              selecteurAction.querySelectorAll<HTMLElement>(".segment").forEach((b) => b.classList.toggle("actif", b.dataset.v === action));
              majResume();
              refocaliser();
            },
          },
        },
        o.l,
      ),
    ),
  );

  const majAffichageMode = () => {
    if (rafale) {
      remplacer(resultat);
      remplacer(
        zoneRafale,
        h(
          "div",
          { class: "carte" },
          h("p", { class: "discret petit" }, t("scan.aide_rafale")),
          selecteurAction,
          resume,
          listeRafale,
          boutonValider,
        ),
      );
      majResume();
    } else {
      remplacer(zoneRafale);
      if (produitAffiche) afficherProduit(produitAffiche);
    }
  };

  const boutonCamera = h(
    "button",
    { class: "btn btn-primaire btn-geant", on: { click: lancerCamera }, disabled: !cameraDisponible() },
    icone("camera"),
    t("scan.ouvrir_camera"),
  );

  conteneur.appendChild(
    h(
      "div",
      { class: "page page-scanner" },
      h("div", { class: "entete-page" }, h("h1", null, t("nav.scanner")), selecteurMode),
      boutonCamera,
      cameraDisponible() ? null : h("p", { class: "avertissement" }, t("scan.https_requis")),
      h(
        "div",
        { class: "ligne saisie-ligne" },
        saisie,
        h("button", { class: "btn", on: { click: () => void traiter(saisie.value).catch(toastErreur) } }, icone("recherche"), h("span", { class: "masque-mobile" }, t("scan.chercher"))),
      ),
      h("p", { class: "discret petit" }, t("scan.aide_usb")),
      zoneRafale,
      resultat,
    ),
  );
  majAffichageMode();
  refocaliser();

  // Code transmis par la navigation (scanner USB utilisé depuis une autre page).
  const codeInitial = params.requete.get("code");
  if (codeInitial) void traiter(codeInitial).catch(toastErreur);
  else if (params.requete.get("camera") === "1" && cameraDisponible()) lancerCamera();
  if (codeInitial || params.requete.has("camera")) history.replaceState(null, "", "#/scanner");

  // Mises à jour en direct du produit affiché (autre appareil).
  const desabonnements = [
    bus.on("scan:code", (c) => void traiter(String(c)).catch(toastErreur)),
    bus.on("ws:produit", (p) => {
      const maj = p as Produit;
      if (!rafale && produitAffiche?.id === maj.id) {
        // On ne remplace pas le panneau si l'utilisateur est en train de saisir.
        const actif = document.activeElement;
        if (!actif || !resultat.contains(actif) || actif === saisie) afficherProduit(maj);
        else produitAffiche = maj;
      }
      for (const l of lignes.values()) {
        if (l.produit?.id === maj.id) {
          l.produit = maj;
          majLigne(l);
        }
      }
    }),
    bus.on("ws:produit_supprime", (d) => {
      if (produitAffiche?.id === (d as { id: number }).id) {
        produitAffiche = null;
        remplacer(resultat, h("p", { class: "discret" }, t("produit.supprime_ailleurs")));
      }
    }),
  ];
  const surClic = () => setTimeout(refocaliser, 0);
  conteneur.addEventListener("click", surClic);
  return () => {
    desabonnements.forEach((d) => d());
    conteneur.removeEventListener("click", surClic);
  };
}
