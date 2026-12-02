// Connexion rapide par code PIN, et création du premier administrateur.

import { api } from "../api";
import { champ, h, icone, occupe, remplacer, toastErreur } from "../dom";
import { ouvrirSession } from "../etat";
import { t } from "../i18n";
import type { Statut, Utilisateur } from "../types";

interface ReponseSession {
  jeton: string;
  utilisateur: Utilisateur;
}

/** Affiche l'écran de connexion dans `racine`. */
export function pageConnexion(racine: HTMLElement, statut: Statut, surConnecte: () => Promise<void>): void {
  const titre = h(
    "div",
    { class: "connexion-marque" },
    statut.logo ? h("img", { src: statut.logo, alt: "", class: "logo-grand" }) : h("span", { class: "logo-defaut grand" }, icone("stock")),
    h("h1", null, statut.nom_entreprise || "Scantock"),
  );
  const carte = h("div", { class: "carte carte-etroite connexion" });
  remplacer(racine, h("div", { class: "ecran-centre" }, h("div", null, titre, carte)));
  if (!statut.initialise) installation(carte, surConnecte);
  else choixUtilisateur(carte, statut, surConnecte);
}

/** Premier lancement : création du compte administrateur. */
function installation(carte: HTMLElement, surConnecte: () => Promise<void>): void {
  const entreprise = h("input", { type: "text", autocomplete: "organization", maxlength: "100", placeholder: t("installation.entreprise_exemple") });
  const nom = h("input", { type: "text", autocomplete: "name", maxlength: "50", required: true });
  const pin = h("input", { type: "password", inputmode: "numeric", pattern: "[0-9]{4,8}", maxlength: "8", autocomplete: "new-password", required: true });
  const pin2 = h("input", { type: "password", inputmode: "numeric", pattern: "[0-9]{4,8}", maxlength: "8", autocomplete: "new-password", required: true });
  const bouton = h("button", { class: "btn btn-primaire btn-large", type: "submit" }, t("installation.creer"));
  const form = h(
    "form",
    {
      on: {
        submit: (e) => {
          e.preventDefault();
          if (pin.value !== pin2.value) {
            toastErreur(t("installation.pins_differents"));
            return;
          }
          void occupe(bouton, async () => {
            const r = await api<ReponseSession>("POST", "/installation", {
              nom: nom.value,
              pin: pin.value,
              nom_entreprise: entreprise.value,
            });
            ouvrirSession(r.jeton, r.utilisateur);
            await surConnecte();
          });
        },
      },
    },
    h("h2", null, t("installation.titre")),
    h("p", { class: "discret" }, t("installation.intro")),
    champ(t("installation.entreprise"), entreprise),
    champ(t("installation.nom_admin"), nom),
    champ(t("installation.pin"), pin, t("installation.pin_aide")),
    champ(t("installation.pin_confirmation"), pin2),
    bouton,
  );
  remplacer(carte, form);
  nom.focus();
}

/** Liste des utilisateurs puis pavé numérique. */
function choixUtilisateur(carte: HTMLElement, statut: Statut, surConnecte: () => Promise<void>): void {
  const grille = h(
    "div",
    { class: "grille-utilisateurs" },
    statut.utilisateurs.map((u) =>
      h(
        "button",
        { class: "tuile-utilisateur", on: { click: () => pave(carte, statut, u, surConnecte) } },
        h("span", { class: "avatar" }, u.nom.slice(0, 1).toUpperCase()),
        h("span", null, u.nom),
      ),
    ),
  );
  remplacer(carte, h("h2", null, t("connexion.qui")), grille);
  if (statut.utilisateurs.length === 1) pave(carte, statut, statut.utilisateurs[0], surConnecte);
}

/** Pavé numérique de saisie du PIN. */
function pave(
  carte: HTMLElement,
  statut: Statut,
  u: { id: number; nom: string },
  surConnecte: () => Promise<void>,
): void {
  let saisie = "";
  const points = h("div", { class: "pin-points", "aria-live": "polite" });
  const erreur = h("p", { class: "pin-erreur", role: "alert" });
  let envoiEnCours = false;

  const maj = () => {
    remplacer(points, Array.from({ length: Math.max(4, saisie.length) }, (_, i) => h("span", { class: i < saisie.length ? "plein" : "" })));
  };
  const valider = async () => {
    if (saisie.length < 4 || envoiEnCours) return;
    envoiEnCours = true;
    try {
      const r = await api<ReponseSession>("POST", "/connexion", { utilisateur_id: u.id, pin: saisie });
      ouvrirSession(r.jeton, r.utilisateur);
      await surConnecte();
    } catch (e) {
      saisie = "";
      maj();
      remplacer(erreur, e instanceof Error ? e.message : String(e));
      carte.classList.remove("secousse");
      void carte.offsetWidth;
      carte.classList.add("secousse");
    } finally {
      envoiEnCours = false;
    }
  };
  const taper = (c: string) => {
    remplacer(erreur);
    if (c === "⌫") saisie = saisie.slice(0, -1);
    else if (c === "✓") void valider();
    else if (saisie.length < 8) saisie += c;
    maj();
  };
  const touches = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "⌫", "0", "✓"];
  const clavier = h(
    "div",
    { class: "pave" },
    touches.map((c) =>
      h(
        "button",
        {
          class: `touche${c === "✓" ? " touche-ok" : ""}`,
          type: "button",
          "aria-label": c === "⌫" ? t("connexion.effacer") : c === "✓" ? t("connexion.valider") : c,
          on: { click: () => taper(c) },
        },
        c,
      ),
    ),
  );
  // Saisie au clavier physique.
  const surTouche = (e: KeyboardEvent) => {
    if (!carte.isConnected) {
      document.removeEventListener("keydown", surTouche);
      return;
    }
    if (/^[0-9]$/.test(e.key)) taper(e.key);
    else if (e.key === "Backspace") taper("⌫");
    else if (e.key === "Enter") taper("✓");
    else if (e.key === "Escape" && statut.utilisateurs.length > 1) {
      document.removeEventListener("keydown", surTouche);
      choixUtilisateur(carte, statut, surConnecte);
    }
  };
  document.addEventListener("keydown", surTouche);
  maj();
  remplacer(
    carte,
    h(
      "div",
      { class: "pave-entete" },
      statut.utilisateurs.length > 1
        ? h(
            "button",
            {
              class: "btn-icone",
              "aria-label": t("commun.retour"),
              on: {
                click: () => {
                  document.removeEventListener("keydown", surTouche);
                  choixUtilisateur(carte, statut, surConnecte);
                },
              },
            },
            icone("retour"),
          )
        : null,
      h("h2", null, t("connexion.bonjour", { nom: u.nom })),
    ),
    h("p", { class: "discret" }, t("connexion.saisir_pin")),
    points,
    erreur,
    clavier,
  );
}
