// Gestion des utilisateurs (administrateurs uniquement).

import { api } from "../api";
import { chargement } from "../composants";
import { champ, confirmer, fenetre, h, icone, liste, occupe, remplacer, toast, toastErreur } from "../dom";
import { bus, etat, peut } from "../etat";
import { dateHeure, t } from "../i18n";
import type { Parametres } from "../main";
import type { Role, Utilisateur } from "../types";

const ROLES: Role[] = ["admin", "utilisateur", "lecture"];

export function pageUtilisateurs(conteneur: HTMLElement, _p: Parametres): () => void {
  if (!peut("admin")) {
    conteneur.appendChild(h("div", { class: "page" }, h("p", null, t("reglages.reserve_admin"))));
    return () => undefined;
  }
  const zone = h("div", { class: "liste-utilisateurs" });

  const formulaire = (u: Utilisateur | null) => {
    const nom = h("input", { type: "text", maxlength: "50", required: true, props: { value: u?.nom ?? "" } });
    const role = liste(ROLES.map((r) => ({ valeur: r, libelle: t(`role.${r}`) })), u?.role ?? "utilisateur");
    const pin = h("input", {
      type: "password",
      inputmode: "numeric",
      pattern: "[0-9]{4,8}",
      maxlength: "8",
      autocomplete: "new-password",
      required: !u,
      placeholder: u ? t("utilisateurs.pin_inchange") : "",
    });
    const ok = h("button", { class: "btn btn-primaire", type: "submit" }, t("commun.enregistrer"));
    const f = fenetre(
      u ? t("utilisateurs.modifier") : t("utilisateurs.nouveau"),
      h(
        "form",
        {
          on: {
            submit: (e) => {
              e.preventDefault();
              void occupe(ok, async () => {
                const corps = { nom: nom.value, role: role.value, pin: pin.value || null };
                if (u) await api("PUT", `/utilisateurs/${u.id}`, corps);
                else await api("POST", "/utilisateurs", corps);
                toast(t("utilisateurs.enregistre"), "succes");
                f.fermer();
                void charger();
              });
            },
          },
        },
        champ(t("utilisateurs.nom"), nom),
        champ(t("utilisateurs.role"), role, t("utilisateurs.roles_aide")),
        champ(t("utilisateurs.pin"), pin, t("installation.pin_aide")),
        h("div", { class: "actions" }, ok),
      ),
    );
  };

  const charger = async () => {
    try {
      const us = await api<Utilisateur[]>("GET", "/utilisateurs");
      remplacer(
        zone,
        us.map((u) =>
          h(
            "div",
            { class: "ligne-utilisateur" },
            h("span", { class: "avatar" }, u.nom.slice(0, 1).toUpperCase()),
            h(
              "div",
              { class: "utilisateur-texte" },
              h("strong", null, u.nom, u.id === etat.utilisateur?.id ? ` (${t("utilisateurs.vous")})` : ""),
              h("span", { class: "discret petit" }, `${t(`role.${u.role}`)} · ${t("utilisateurs.depuis", { date: dateHeure(u.cree_le) })}`),
            ),
            h(
              "span",
              { class: "actions-ligne" },
              h("button", { class: "btn-icone", "aria-label": t("commun.modifier"), on: { click: () => formulaire(u) } }, icone("modifier")),
              u.id !== etat.utilisateur?.id
                ? h(
                    "button",
                    {
                      class: "btn-icone",
                      "aria-label": t("commun.supprimer"),
                      on: {
                        click: async () => {
                          if (!(await confirmer(t("utilisateurs.supprimer_confirmer", { nom: u.nom }), t("commun.supprimer"), true))) return;
                          try {
                            await api("DELETE", `/utilisateurs/${u.id}`);
                            void charger();
                          } catch (e) {
                            toastErreur(e);
                          }
                        },
                      },
                    },
                    icone("supprimer"),
                  )
                : null,
            ),
          ),
        ),
      );
    } catch (e) {
      toastErreur(e);
    }
  };

  conteneur.appendChild(
    h(
      "div",
      { class: "page" },
      h(
        "div",
        { class: "entete-page" },
        h("h1", null, t("nav.utilisateurs")),
        h("div", { class: "actions-page" }, h("button", { class: "btn btn-primaire", on: { click: () => formulaire(null) } }, icone("plus"), t("utilisateurs.nouveau"))),
      ),
      h("div", { class: "carte" }, zone),
      h("div", { class: "carte" }, h("h2", null, t("utilisateurs.roles")), h("ul", null, ROLES.map((r) => h("li", null, h("strong", null, t(`role.${r}`)), ` — ${t(`role.${r}_detail`)}`)))),
    ),
  );
  chargement(zone);
  void charger();
  const desabonner = bus.on("ws:utilisateurs", () => void charger());
  return desabonner;
}
