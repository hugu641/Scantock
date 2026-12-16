// Page Scanner : lecture d'un code (caméra, scanner USB ou saisie), fiche produit
// et mouvements rapides : une action (ajouter, retirer, compter) peut s'appliquer à chaque scan.

import { api, ErreurApi } from "../api";
import { ficheProduit, formulaireProduit, panneauMouvement, quantite } from "../composants";
import { fenetre, h, icone, occupe, remplacer, toast, toastErreur } from "../dom";
import { estMobileTauri } from "../plateforme";
import { bus, ecrireLocal, lireLocal, peut } from "../etat";
import { nombre, t } from "../i18n";
import type { Parametres } from "../main";
import { allerA } from "../navigation";
import { bip, cameraDisponible, normaliserCode, scannerCamera } from "../scanner";
import {
  appairageActif,
  arreterAppairage,
  estCodeDistant,
  estNotreSession,
  estOrdinateur,
  libererCreation,
  ouvrirAppairage,
  reserverCreationPC,
} from "../appairage";
import type { Produit } from "../types";

type ActionRafale = "entree" | "sortie" | "comptage";

/**
 * QR d'une page de l'application (étiquette « catégorie » qui ouvre la liste
 * scannable, etc.) : renvoie la route interne à ouvrir, sinon `null`.
 */
function routeDepuisQr(brut: string): string | null {
  const m = /#\/([^\s#]+)$/.exec(brut.trim());
  if (!m) return null;
  return /^(stock|produit|historique|etiquettes)(?:[/?]|$)/.test(m[1]) ? m[1] : null;
}

/** Ligne du mode rafale. */
interface LigneRafale {
  produit: Produit | null;
  code: string;
  compte: number;
  el: HTMLElement;
}

export function pageScanner(conteneur: HTMLElement, params: Parametres): () => void {
  // Mode choisi : « fiche » (afficher le produit) ou une action appliquée à chaque scan.
  type Mode = "fiche" | ActionRafale;
  const modesValides: Mode[] = ["fiche", "entree", "sortie", "comptage"];
  const modeLu = lireLocal("scanner:mode") as Mode | null;
  let mode: Mode = modeLu && modesValides.includes(modeLu) ? modeLu : "fiche";
  let rafale = mode !== "fiche";
  let action: ActionRafale = mode === "fiche" ? "comptage" : mode;
  let produitAffiche: Produit | null = null;
  const lignes = new Map<string, LigneRafale>();

  const saisie = h("input", {
    type: "text",
    class: "saisie-scan",
    "data-scan": "1",
    "data-tuto": "saisie",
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
    // Sur l'application mobile il n'y a pas de douchette USB : forcer le focus ferait
    // remonter le clavier en permanence (et par-dessus la caméra native, ce qui plante
    // le scan sur certains téléphones). On laisse donc le clavier tranquille.
    if (estMobileTauri) return;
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

  /** Code inconnu affiché (pour suivre une création faite sur le téléphone). */
  let codeInconnu: string | null = null;
  /** Vrai pendant que ce PC remplit le formulaire de création. */
  let creationIci = false;

  const afficherInconnu = (code: string) => {
    produitAffiche = null;
    codeInconnu = code;
    creationIci = false;
    const zoneCreation = h("div");
    const formulaireIci = () => {
      creationIci = true;
      remplacer(
        zoneCreation,
        h("h2", null, t("scan.creer_produit")),
        formulaireProduit(null, { code }, (p) => {
          creationIci = false;
          afficherProduit(p);
        }, () => {
          creationIci = false;
          if (estCodeDistant(code)) {
            libererCreation(code);
            choixDistant();
          } else remplacer(resultat);
        }),
      );
    };
    // Code venu du téléphone : la création peut se faire ici OU sur le téléphone.
    const choixDistant = () => {
      const ici = h("button", { class: "btn btn-primaire" }, icone("plus"), t("scan.creer_sur_pc"));
      ici.addEventListener("click", () =>
        void occupe(ici, async () => {
          if (await reserverCreationPC(code)) formulaireIci();
        }),
      );
      remplacer(zoneCreation, h("p", { class: "discret" }, t("scan.inconnu_telephone")), h("div", { class: "actions gauche" }, ici));
    };
    if (!peut("utilisateur")) remplacer(zoneCreation, h("p", { class: "discret" }, t("scan.inconnu_lecture")));
    else if (estCodeDistant(code)) choixDistant();
    else formulaireIci();
    afficherCreationTelephone = (ou) => {
      if (creationIci) return;
      if (ou === "telephone") {
        remplacer(zoneCreation, h("div", { class: "bandeau-attente" }, h("span", { class: "spinner" }), h("strong", null, t("scan.creation_telephone"))));
      } else if (peut("utilisateur")) choixDistant();
    };
    remplacer(
      resultat,
      h(
        "div",
        { class: "carte" },
        h("div", { class: "bandeau-inconnu" }, icone("alerte"), h("div", null, h("strong", null, t("scan.inconnu")), h("div", { class: "code" }, code))),
        zoneCreation,
      ),
    );
  };
  let afficherCreationTelephone: ((ou: "telephone" | "pc" | null) => void) | null = null;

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
                  click: async () => {
                    const distant = estCodeDistant(l.code);
                    if (distant && !(await reserverCreationPC(l.code))) return;
                    let cree = false;
                    const f = fenetre(
                      t("scan.creer_produit"),
                      formulaireProduit(null, { code: l.code, quantite: action === "comptage" ? l.compte : 0 }, (nouveau) => {
                        cree = true;
                        const creeLocal = nouveau;
                        f.fermer();
                        lignes.delete(`c${l.code}`);
                        l.produit = creeLocal;
                        // En comptage, le compte devient la quantité initiale (et reste à valider).
                        lignes.set(`p${creeLocal.id}`, l);
                        majLigne(l);
                        majResume();
                      }),
                      { large: true, surFermeture: () => { if (distant && !cree) libererCreation(l.code); } },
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
  const qteParScan = h("input", {
    type: "number",
    inputmode: "decimal",
    min: "0",
    step: "any",
    class: "qte-saisie petite",
    "aria-label": t("scan.qte_par_scan"),
    props: { value: lireLocal("scanner:qte") ?? "1" },
  });
  qteParScan.addEventListener("change", () => ecrireLocal("scanner:qte", qteParScan.value));
  const lireQteParScan = () => {
    const v = parseFloat(qteParScan.value.replace(",", "."));
    return Number.isFinite(v) && v > 0 ? v : 1;
  };
  const zoneQte = h("label", { class: "ligne qte-par-scan" }, h("span", null, t("scan.qte_par_scan")), qteParScan);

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
    const q = lireQteParScan();
    const r = await api<{ produit: Produit }>("POST", `/produits/${p.id}/mouvements`, { type: action, quantite: q });
    l.compte += q;
    l.produit = r.produit;
    majLigne(l);
    majResume();
    return `${p.nom} ${action === "entree" ? "+" : "−"}${nombre(q)} → ${quantite(r.produit.quantite, r.produit.unite)}`;
  };

  // ------------------------------------------------------------ Entrées

  const traiter = async (brut: string, ficheSeulement = false): Promise<string | void> => {
    // QR d'une page de l'app (catégorie, fiche…) : on ouvre la page directement.
    const route = routeDepuisQr(brut);
    if (route) {
      allerA(route);
      return;
    }
    const code = normaliserCode(brut);
    if (!code) return;
    saisie.value = "";
    if (ficheSeulement && rafale) {
      // Action choisie sur le téléphone : le PC n'applique pas la sienne.
      const p = await chercher(code);
      toast(p ? t("scan.choix_telephone", { nom: p.nom }) : t("scan.inconnu_sur_telephone", { code }), "info");
      return;
    }
    if (rafale) return traiterRafale(code);
    const p = await chercher(code);
    if (p) afficherProduit(p);
    else afficherInconnu(code);
  };

  const lancerCamera = () => {
    // Ferme le clavier éventuel avant d'ouvrir la caméra native (évite un conflit
    // d'affichage qui plante le scan sur certains téléphones).
    (document.activeElement as HTMLElement | null)?.blur?.();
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
    { class: "segments modes-scan", "data-tuto": "modes", role: "tablist", "aria-label": t("scan.a_chaque_scan") },
    (
      [
        { v: "fiche", l: t("scan.mode_fiche"), i: "recherche" },
        { v: "entree", l: t("scan.mode_ajouter"), i: "plus" },
        { v: "sortie", l: t("scan.mode_retirer"), i: "moins" },
        { v: "comptage", l: t("scan.mode_compter"), i: "inventaire" },
      ] as { v: Mode; l: string; i: string }[]
    ).map((o) =>
      h(
        "button",
        {
          class: `segment mode-${o.v}${mode === o.v ? " actif" : ""}`,
          role: "tab",
          "data-v": o.v,
          "aria-selected": String(mode === o.v),
          on: {
            click: () => {
              if (o.v === mode) return;
              // Changer d'action vide la liste en cours (sauf comptage non validé : on prévient).
              lignes.clear();
              remplacer(listeRafale);
              mode = o.v;
              rafale = mode !== "fiche";
              if (mode !== "fiche") action = mode;
              ecrireLocal("scanner:mode", mode);
              selecteurMode.querySelectorAll<HTMLElement>(".segment").forEach((b) => {
                b.classList.toggle("actif", b.dataset.v === mode);
                b.setAttribute("aria-selected", String(b.dataset.v === mode));
              });
              majAffichageMode();
              refocaliser();
            },
          },
        },
        icone(o.i),
        h("span", null, o.l),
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
          h("p", { class: "discret petit" }, t(`scan.aide_${action}`)),
          action === "comptage" ? null : zoneQte,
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

  // Sur PC : le téléphone sert de douchette (QR à scanner). Sur mobile : la caméra.
  const surPC = estOrdinateur();
  const boutonTelephone = h(
    "button",
    { class: `btn ${surPC ? "btn-primaire btn-geant" : ""}`, "data-tuto": "telephone", on: { click: () => void ouvrirAppairage().catch(toastErreur) } },
    icone("qr"),
    t("scan.avec_telephone"),
  );
  const boutonCamera = h(
    "button",
    { class: `btn ${surPC ? "" : "btn-primaire btn-geant"}`, "data-tuto": "camera", on: { click: lancerCamera }, disabled: !cameraDisponible() },
    icone("camera"),
    surPC ? t("scan.webcam") : t("scan.ouvrir_camera"),
  );
  const bandeauTelephone = h("div", { class: "bandeau-telephone" });
  const majBandeau = () => {
    const a = appairageActif();
    bandeauTelephone.hidden = !a;
    if (!a) return;
    remplacer(
      bandeauTelephone,
      h("span", { class: `point${a.telephoneConnecte ? " ok" : ""}` }),
      h("span", { class: "bandeau-texte" }, a.telephoneConnecte ? t("appairage.bandeau_connecte") : t("appairage.attente")),
      h("button", { class: "btn btn-petit", on: { click: () => void ouvrirAppairage().catch(toastErreur) } }, t("appairage.voir_qr")),
      h("button", { class: "btn btn-petit", on: { click: () => void arreterAppairage() } }, t("appairage.arreter")),
    );
  };
  majBandeau();
  // Sur l'application mobile, « scanner avec mon téléphone » (appairage) n'a aucun
  // sens : le téléphone EST le scanner. On ne montre que la caméra.
  const boutons = surPC
    ? [boutonTelephone, h("div", { class: "ligne wrap boutons-secondaires" }, boutonCamera)]
    : estMobileTauri
      ? [boutonCamera]
      : [boutonCamera, h("div", { class: "ligne wrap boutons-secondaires" }, boutonTelephone)];

  conteneur.appendChild(
    h(
      "div",
      { class: "page page-scanner" },
      h("div", { class: "entete-page" }, h("h1", null, t("nav.scanner"))),
      bandeauTelephone,
      boutons,
      cameraDisponible() || surPC ? null : h("p", { class: "avertissement" }, t("scan.https_requis")),
      h("div", { class: "choix-action" }, h("span", { class: "libelle-action" }, t("scan.a_chaque_scan")), selecteurMode),
      h(
        "div",
        { class: "ligne saisie-ligne" },
        saisie,
        h("button", { class: "btn", on: { click: () => void traiter(saisie.value).catch(toastErreur) } }, icone("recherche"), h("span", { class: "masque-mobile" }, t("scan.chercher"))),
      ),
      estMobileTauri ? null : h("p", { class: "discret petit" }, t("scan.aide_usb")),
      zoneRafale,
      resultat,
    ),
  );
  majAffichageMode();
  refocaliser();

  // Code transmis par la navigation (scanner USB utilisé depuis une autre page).
  const codeInitial = params.requete.get("code");
  if (codeInitial) void traiter(codeInitial, params.requete.get("fiche") === "1").catch(toastErreur);
  else if (params.requete.get("telephone") === "1") void ouvrirAppairage().catch(toastErreur);
  else if (params.requete.get("camera") === "1" && cameraDisponible()) lancerCamera();
  if (codeInitial || params.requete.has("camera") || params.requete.has("telephone")) history.replaceState(null, "", "#/scanner");

  // Mises à jour en direct du produit affiché (autre appareil).
  const desabonnements = [
    bus.on("scan:code", (c) => {
      const { code, ficheSeulement } = c as { code: string; ficheSeulement?: boolean };
      void traiter(code, ficheSeulement).catch(toastErreur);
    }),
    bus.on("appairage", majBandeau),
    bus.on("ws:creation_distante", (d) => {
      const { session, code, ou } = d as { session: string; code: string; ou: "telephone" | "pc" | null };
      if (estNotreSession(session) && code === codeInconnu && produitAffiche === null) afficherCreationTelephone?.(ou);
    }),
    bus.on("ws:produit", (p) => {
      const maj = p as Produit;
      // Article inconnu créé sur le téléphone (ou un autre poste) : on affiche sa fiche.
      if (!rafale && codeInconnu && produitAffiche === null && !creationIci && maj.codes.includes(codeInconnu)) {
        codeInconnu = null;
        afficherProduit(maj);
        return;
      }
      for (const l of [...lignes.values()]) {
        if (!l.produit && maj.codes.includes(l.code)) {
          lignes.delete(`c${l.code}`);
          l.produit = maj;
          lignes.set(`p${maj.id}`, l);
          majLigne(l);
          majResume();
        }
      }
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
