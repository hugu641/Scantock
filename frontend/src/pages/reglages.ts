// Réglages : entreprise, apparence, unités, catégories, emplacements, connexion des
// appareils, import / export, sauvegarde et restauration.

import { api, apiFichier, chargerImage, empreinteEpinglee, requete, telechargerBlob, urlApi, urlImage, urlServeur } from "../api";
import { fenetre, champ, confirmer, h, icone, liste, occupe, remplacer, toast, toastErreur } from "../dom";
import { bus, chargerReferentiels, etat, fermerSession, peut } from "../etat";
import { dateHeure, t } from "../i18n";
import type { Parametres } from "../main";
import { allerA } from "../navigation";
import { lancerTutoriel, ouvrirGuidePdf } from "../tutoriel";
import { estMobileTauri, estTauri, natif, ouvrirExterne } from "../plateforme";
import { activerPush, desactiverPush, etatPush, pushPossible, testerPush } from "../notifications-push";
import { definirNotifsRupture, notifsRuptureActives } from "../notifications-app";
import { appliquerTheme, themeChoisi, type Theme } from "../theme";
import type { Categorie, Emplacement, InfoConnexion, RapportImport, Statut, Utilisateur } from "../types";

/** Ajoute la date et l'heure au nom du fichier : stock.xlsx → stock-2026-12-18-14h05.xlsx */
function nomDate(nom: string): string {
  const d = new Date();
  const z = (n: number) => String(n).padStart(2, "0");
  const marque = `${d.getFullYear()}-${z(d.getMonth() + 1)}-${z(d.getDate())}-${z(d.getHours())}h${z(d.getMinutes())}`;
  const i = nom.lastIndexOf(".");
  return i > 0 ? `${nom.slice(0, i)}-${marque}${nom.slice(i)}` : `${nom}-${marque}`;
}

function enBase64(octets: Uint8Array): string {
  let binaire = "";
  for (let i = 0; i < octets.length; i += 0x8000) binaire += String.fromCharCode(...octets.subarray(i, i + 0x8000));
  return btoa(binaire);
}

function tailleLisible(octets: number): string {
  if (octets < 1024) return `${octets} o`;
  if (octets < 1024 * 1024) return `${Math.round(octets / 1024)} Ko`;
  return `${(octets / 1024 / 1024).toFixed(1).replace(".", ",")} Mo`;
}

/** Télécharge un fichier de l'API (export, sauvegarde) et dit clairement où il est. */
export async function telechargerFichier(bouton: HTMLButtonElement | null, chemin: string, nom: string, contenu?: string, dater = true): Promise<void> {
  const nomFinal = dater ? nomDate(nom) : nom;
  await occupe(bouton, async () => {
    if (estTauri && estMobileTauri) {
      // Android : le navigateur du système gère le téléchargement.
      await ouvrirExterne(urlApi(chemin, true));
      toast(t("telechargement.android", { nom: nomFinal }), "info", 8000);
      return;
    }
    const blob = await telechargerBlob(chemin);
    if (estTauri) {
      // Application PC : enregistré directement dans Téléchargements.
      const complet = await natif.enregistrerTelechargement(nomFinal, enBase64(new Uint8Array(await blob.arrayBuffer())));
      const ouvrir = h("button", { class: "btn btn-primaire", type: "button" }, icone("telecharger"), t("telechargement.ouvrir"));
      const dossier = h("button", { class: "btn", type: "button" }, t("telechargement.dossier"));
      const f = fenetre(
        t("telechargement.titre"),
        h(
          "div",
          { class: "telechargement-ok" },
          h("p", null, t("telechargement.enregistre")),
          h("p", { class: "chemin-fichier" }, complet),
          h("p", { class: "discret petit" }, `${tailleLisible(blob.size)}${contenu ? ` · ${contenu}` : ""}`),
          h("div", { class: "actions" }, dossier, ouvrir),
        ),
      );
      ouvrir.addEventListener("click", () => {
        natif.ouvrirFichier(complet, false).then(f.fermer, toastErreur);
      });
      dossier.addEventListener("click", () => {
        natif.ouvrirFichier(complet, true).then(f.fermer, toastErreur);
      });
      return;
    }
    const url = URL.createObjectURL(blob);
    const a = h("a", { href: url, download: nomFinal, hidden: true });
    document.body.appendChild(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 10000);
    fenetre(
      t("telechargement.titre"),
      h(
        "div",
        { class: "telechargement-ok" },
        h("p", null, t("telechargement.navigateur")),
        h("p", { class: "chemin-fichier" }, nomFinal),
        h("p", { class: "discret petit" }, `${tailleLisible(blob.size)}${contenu ? ` · ${contenu}` : ""}`),
        h("p", { class: "discret petit" }, t("telechargement.navigateur_aide")),
      ),
    );
  });
}

/** Formate une empreinte de certificat : AB:CD:… */
export function empreinteLisible(e: string): string {
  return (e.match(/.{1,2}/g) ?? []).join(":").toUpperCase();
}

function section(titre: string, nomIcone: string, ...contenu: (Node | null)[]): HTMLElement {
  return h("section", { class: "carte" }, h("h2", null, icone(nomIcone), titre), contenu);
}

/** Lit un fichier image et le réduit en data URL PNG (logo). */
async function logoEnDataUrl(fichier: File): Promise<string> {
  const bitmap = await createImageBitmap(fichier);
  const cote = 256;
  const echelle = Math.min(1, cote / Math.max(bitmap.width, bitmap.height));
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(bitmap.width * echelle));
  canvas.height = Math.max(1, Math.round(bitmap.height * echelle));
  canvas.getContext("2d")?.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
  return canvas.toDataURL("image/png");
}

// ------------------------------------------------------------- Entreprise

function sectionEntreprise(): HTMLElement {
  const admin = peut("admin");
  const nom = h("input", { type: "text", maxlength: "100", disabled: !admin, props: { value: etat.reglages.nom_entreprise ?? "" } });
  const devise = liste(
    ["EUR", "CHF", "CAD", "USD", "GBP", "XOF", "XAF", "MAD", "TND"].map((d) => ({ valeur: d, libelle: d })),
    etat.reglages.devise || "EUR",
    { disabled: !admin },
  );
  let logo = etat.reglages.logo ?? "";
  const apercuLogo = h("div", { class: "apercu-logo" });
  const majLogo = () => remplacer(apercuLogo, logo ? h("img", { src: logo, alt: t("reglages.logo") }) : h("span", { class: "discret" }, t("reglages.aucun_logo")));
  majLogo();
  const fichierLogo = h("input", { type: "file", accept: "image/png,image/jpeg,image/webp,image/svg+xml", hidden: true });
  fichierLogo.addEventListener("change", async () => {
    const f = fichierLogo.files?.[0];
    if (!f) return;
    try {
      logo = await logoEnDataUrl(f);
      majLogo();
    } catch (e) {
      toastErreur(e);
    }
  });
  const suiviPrix = h("input", { type: "checkbox", disabled: !admin, props: { checked: etat.reglages.suivi_prix === "1" } });
  const enregistrer = h("button", { class: "btn btn-primaire" }, t("commun.enregistrer"));
  enregistrer.addEventListener("click", () =>
    void occupe(enregistrer, async () => {
      etat.reglages = await api("PUT", "/reglages", {
        nom_entreprise: nom.value,
        devise: devise.value,
        logo,
        suivi_prix: suiviPrix.checked ? "1" : "0",
      });
      bus.emit("reglages");
      toast(t("reglages.enregistres"), "succes");
    }),
  );
  return section(
    t("reglages.entreprise"),
    "accueil",
    h("div", { class: "grille-2" }, champ(t("reglages.nom_entreprise"), nom), champ(t("reglages.devise"), devise)),
    h(
      "div",
      { class: "champ" },
      h("label", null, t("reglages.logo")),
      h(
        "div",
        { class: "ligne" },
        apercuLogo,
        admin ? h("button", { class: "btn btn-petit", on: { click: () => fichierLogo.click() } }, t("reglages.choisir_logo")) : null,
        admin && logo ? h("button", { class: "btn btn-petit", on: { click: () => { logo = ""; majLogo(); } } }, t("commun.retirer")) : null,
        fichierLogo,
      ),
    ),
    h("div", { class: "champ" }, h("label", { class: "case" }, suiviPrix, t("reglages.suivi_prix")), h("small", { class: "aide" }, t("reglages.suivi_prix_aide"))),
    admin ? h("div", { class: "actions" }, enregistrer) : h("p", { class: "discret petit" }, t("reglages.reserve_admin")),
  );
}

// ------------------------------------------------------------- Alertes

/** Configuration des alertes de stock bas (ntfy et e-mail). */
function sectionAlertes(): HTMLElement {
  const r = etat.reglages;
  const champTexte = (cle: string, attrs: Record<string, string> = {}) =>
    h("input", { type: "text", autocomplete: "off", ...attrs, props: { value: r[cle] ?? "" } });
  const ntfy = champTexte("alerte_ntfy", { type: "url", placeholder: "https://ntfy.sh/mon-atelier-x7k2" });
  const ntfyJeton = champTexte("alerte_ntfy_jeton", { type: "password" });
  const emails = champTexte("alerte_emails", { placeholder: "chef@exemple.fr, magasin@exemple.fr" });
  const smtpHote = champTexte("smtp_hote", { placeholder: "smtp.gmail.com" });
  const smtpPort = champTexte("smtp_port", { inputmode: "numeric", placeholder: "587" });
  const smtpSecurite = liste(
    [
      { valeur: "starttls", libelle: "STARTTLS (port 587)" },
      { valeur: "tls", libelle: "TLS (port 465)" },
      { valeur: "aucune", libelle: t("reglages.smtp_aucune") },
    ],
    r.smtp_securite || "starttls",
  );
  const smtpUtilisateur = champTexte("smtp_utilisateur", { autocomplete: "username" });
  const smtpMdp = champTexte("smtp_mot_de_passe", { type: "password", autocomplete: "new-password" });
  const smtpExpediteur = champTexte("smtp_expediteur", { placeholder: "stock@exemple.fr" });

  // QR pour s'abonner depuis le téléphone (ouvre la page ntfy du sujet).
  const qr = h("img", { class: "qr qr-ntfy", alt: t("reglages.ntfy_qr") });
  const zoneQr = h("div", { class: "qr-connexion" }, qr, h("p", { class: "discret petit" }, t("reglages.ntfy_qr_aide")));
  const majQr = () => {
    const u = ntfy.value.trim();
    zoneQr.hidden = !/^https?:\/\/.+\/.+/.test(u);
    if (!zoneQr.hidden) chargerImage(qr, `/qr.svg${requete({ texte: u, taille: 220 })}`);
  };
  ntfy.addEventListener("change", majQr);
  majQr();

  const generer = h("button", { class: "btn btn-petit", type: "button" }, t("reglages.ntfy_generer"));
  generer.addEventListener("click", () => {
    const alea = Array.from(crypto.getRandomValues(new Uint8Array(6)), (o) => o.toString(36).padStart(2, "0")).join("").slice(0, 10);
    ntfy.value = `https://ntfy.sh/scantock-${alea}`;
    majQr();
  });

  const enregistrer = h("button", { class: "btn btn-primaire" }, t("commun.enregistrer"));
  const valeurs = () => ({
    alerte_ntfy: ntfy.value.trim(),
    alerte_ntfy_jeton: ntfyJeton.value,
    alerte_emails: emails.value.trim(),
    smtp_hote: smtpHote.value.trim(),
    smtp_port: smtpPort.value.trim(),
    smtp_securite: smtpSecurite.value,
    smtp_utilisateur: smtpUtilisateur.value.trim(),
    smtp_mot_de_passe: smtpMdp.value,
    smtp_expediteur: smtpExpediteur.value.trim(),
  });
  enregistrer.addEventListener("click", () =>
    void occupe(enregistrer, async () => {
      etat.reglages = await api("PUT", "/reglages", valeurs());
      toast(t("reglages.enregistres"), "succes");
    }),
  );
  const tester = h("button", { class: "btn" }, t("reglages.alertes_tester"));
  tester.addEventListener("click", () =>
    void occupe(tester, async () => {
      // On enregistre d'abord pour tester la configuration affichée.
      etat.reglages = await api("PUT", "/reglages", valeurs());
      const res = await api<{ ntfy: string | null; email: string | null }>("POST", "/alertes/test");
      for (const [canal, v] of [["ntfy", res.ntfy], ["e-mail", res.email]] as const) {
        if (v === "ok") toast(t("reglages.alertes_ok", { canal }), "succes");
        else if (v) toast(`${canal} : ${v}`, "erreur", 8000);
      }
    }),
  );

  return section(
    t("reglages.alertes"),
    "alerte",
    h("p", { class: "discret petit" }, t("reglages.alertes_intro")),
    h("h3", null, t("reglages.alertes_telephone")),
    h("ol", { class: "petit etapes" }, h("li", null, t("reglages.ntfy_etape1")), h("li", null, t("reglages.ntfy_etape2")), h("li", null, t("reglages.ntfy_etape3"))),
    h("div", { class: "champ" }, h("label", { for: "alerte-ntfy" }, t("reglages.ntfy_url")), h("div", { class: "ligne" }, Object.assign(ntfy, { id: "alerte-ntfy" }), generer)),
    zoneQr,
    h("details", null, h("summary", null, t("reglages.ntfy_avance")), champ(t("reglages.ntfy_jeton"), ntfyJeton, t("reglages.ntfy_jeton_aide"))),
    h("h3", null, t("reglages.alertes_email")),
    champ(t("reglages.alertes_destinataires"), emails, t("reglages.alertes_destinataires_aide")),
    h(
      "details",
      null,
      h("summary", null, t("reglages.smtp")),
      h("p", { class: "discret petit" }, t("reglages.smtp_aide")),
      h("div", { class: "grille-2" }, champ(t("reglages.smtp_hote"), smtpHote), champ(t("reglages.smtp_port"), smtpPort)),
      champ(t("reglages.smtp_securite"), smtpSecurite),
      h("div", { class: "grille-2" }, champ(t("reglages.smtp_utilisateur"), smtpUtilisateur), champ(t("reglages.smtp_mot_de_passe"), smtpMdp)),
      champ(t("reglages.smtp_expediteur"), smtpExpediteur),
    ),
    h("div", { class: "actions" }, tester, enregistrer),
  );
}

// -------------------------------------------------------------- Apparence

function sectionApparence(): HTMLElement {
  const choix = liste(
    [
      { valeur: "auto", libelle: t("reglages.theme_auto") },
      { valeur: "clair", libelle: t("reglages.theme_clair") },
      { valeur: "sombre", libelle: t("reglages.theme_sombre") },
    ],
    themeChoisi(),
  );
  choix.addEventListener("change", () => appliquerTheme(choix.value as Theme));
  return section(t("reglages.apparence"), "reglages", champ(t("reglages.theme"), choix, t("reglages.theme_aide")));
}

// ------------------------------------------------- Assistant IA

function sectionIa(): HTMLElement {
  const r = etat.reglages;
  const url = h("input", { type: "url", placeholder: "https://generativelanguage.googleapis.com/v1beta/openai", props: { value: r.ia_url ?? "" } });
  const modele = h("input", { type: "text", placeholder: "gemini-2.5-flash", props: { value: r.ia_modele ?? "" } });
  const cle = h("input", { type: "password", autocomplete: "new-password", props: { value: r.ia_cle ?? "" } });
  const consignes = h("textarea", { rows: "5", maxlength: "4000", placeholder: t("ia.consignes_exemple"), props: { value: r.ia_consignes ?? "" } });
  // Modèles réellement proposés par le service (les noms changent souvent).
  const listeModeles = h("datalist", { id: "modeles-ia" });
  modele.setAttribute("list", "modeles-ia");
  const etatModeles = h("p", { class: "discret petit etat-modeles" });
  const chargerModeles = async (choisir: boolean) => {
    if (!url.value.trim()) throw new Error(t("ia.url_requise"));
    const r = await api<{ modeles: string[]; recommande: string | null }>("POST", "/ia/modeles", {
      url: url.value.trim(),
      cle: cle.value,
      modele: modele.value.trim(),
    });
    remplacer(listeModeles, r.modeles.map((m) => h("option", { value: m })));
    if (choisir && r.recommande) modele.value = r.recommande;
    etatModeles.textContent = t("ia.modeles_trouves", { n: r.modeles.length });
    return r;
  };
  const voirModeles = h("button", { class: "btn btn-petit", type: "button" }, icone("recherche"), t("ia.voir_modeles"));
  voirModeles.addEventListener("click", () =>
    void occupe(voirModeles, async () => {
      const r = await chargerModeles(!r_modeleValide());
      if (r.modeles.length) {
        modele.focus();
        if (typeof modele.showPicker === "function") {
          try {
            modele.showPicker();
          } catch {
            /* liste affichée au clic */
          }
        }
      }
    }),
  );
  const r_modeleValide = () => Array.from(listeModeles.options).some((o) => o.value === modele.value.trim());
  const preset = (libelle: string, u: string, m: string) => {
    const b = h("button", { class: "btn btn-petit", type: "button" }, libelle);
    b.addEventListener("click", () => {
      url.value = u;
      modele.value = m;
      etatModeles.textContent = "";
      // Avec une clé, on vérifie tout de suite que ce modèle existe encore chez le
      // fournisseur ; sinon on prend le meilleur modèle disponible.
      if (cle.value) void chargerModeles(true).catch(() => undefined);
    });
    return b;
  };
  // Recherche sur Internet : informations fraîches et photos des produits.
  const fournisseur = liste(
    [
      { valeur: "", libelle: t("web.libre") },
      { valeur: "aucun", libelle: t("web.desactivee") },
      { valeur: "serper", libelle: t("web.serper") },
      { valeur: "brave", libelle: t("web.brave") },
    ],
    r.web_fournisseur ?? "",
  );
  const cleWeb = h("input", { type: "password", autocomplete: "new-password", props: { value: r.web_cle ?? "" } });
  const champCleWeb = champ(t("web.cle"), cleWeb, t("web.cle_aide"));
  const majWeb = () => (champCleWeb.hidden = !["serper", "brave"].includes(fournisseur.value));
  fournisseur.addEventListener("change", majWeb);
  majWeb();
  const sourcesWeb = h("textarea", {
    rows: "4",
    maxlength: "2000",
    placeholder: t("web.sources_exemple"),
    props: { value: r.web_sources ?? "" },
  });
  const enregistrer = h("button", { class: "btn btn-primaire" }, t("commun.enregistrer"));
  const sauver = async () => {
    etat.reglages = await api("PUT", "/reglages", {
      web_sources: sourcesWeb.value.trim(),
      ia_url: url.value.trim(),
      ia_modele: modele.value.trim(),
      ia_cle: cle.value,
      ia_consignes: consignes.value.trim(),
      web_fournisseur: fournisseur.value,
      web_cle: cleWeb.value.trim(),
    });
  };
  enregistrer.addEventListener("click", () =>
    void occupe(enregistrer, async () => {
      await sauver();
      toast(t("reglages.enregistres"), "succes");
    }),
  );
  const tester = h("button", { class: "btn" }, t("ia.tester"));
  tester.addEventListener("click", () =>
    void occupe(tester, async () => {
      await sauver();
      const rep = await api<{ modele: string; reponse: string }>("POST", "/ia/tester");
      if (rep.modele && rep.modele !== modele.value.trim()) {
        toast(t("ia.modele_remplace", { ancien: modele.value.trim(), nouveau: rep.modele }), "info", 9000);
        modele.value = rep.modele;
        etat.reglages = await api("GET", "/reglages");
      }
      toast(t("ia.test_ok", { texte: `${rep.modele} : ${rep.reponse.slice(0, 120)}` }), "succes", 7000);
    }),
  );
  return section(
    t("ia.section"),
    "idee",
    h("p", { class: "discret petit" }, t("ia.aide")),
    h(
      "div",
      { class: "actions gauche" },
      preset(t("ia.preset_gemini"), "https://generativelanguage.googleapis.com/v1beta/openai", "gemini-2.5-flash"),
      preset(t("ia.preset_groq"), "https://api.groq.com/openai/v1", "llama-3.3-70b-versatile"),
      preset(t("ia.preset_groq_web"), "https://api.groq.com/openai/v1", "groq/compound"),
    ),
    h("p", { class: "discret petit" }, t("ia.presets_aide")),
    champ(t("ia.url"), url),
    champ(t("ia.modele"), modele, t("ia.modele_aide")),
    h("div", { class: "ligne wrap ligne-modeles" }, voirModeles, etatModeles),
    listeModeles,
    champ(t("ia.cle"), cle, t("ia.cle_aide")),
    champ(t("ia.consignes"), consignes, t("ia.consignes_aide")),
    h("h3", null, t("web.titre")),
    h("p", { class: "discret petit" }, t("web.aide")),
    champ(t("web.fournisseur"), fournisseur),
    champCleWeb,
    champ(t("web.sources"), sourcesWeb, t("web.sources_aide")),
    h("div", { class: "actions" }, enregistrer, tester),
  );
}

// ------------------------------------------------- Notifications push

function sectionPush(): HTMLElement {
  const statut = h("p", { class: "discret" });
  const actions = h("div", { class: "actions" });
  const rafraichir = async () => {
    const e = await etatPush();
    remplacer(statut, t(`push.etat_${e}`));
    const bouton = (libelle: string, action: () => Promise<void>, primaire = false) => {
      const b = h("button", { class: primaire ? "btn btn-primaire" : "btn", type: "button" }, libelle);
      b.addEventListener("click", () => void occupe(b, async () => { await action(); await rafraichir(); }));
      return b;
    };
    if (e === "inactif") remplacer(actions, bouton(t("push.activer"), activerPush, true));
    else if (e === "actif")
      remplacer(
        actions,
        bouton(t("push.tester"), async () => { await testerPush(); toast(t("push.test_envoye"), "succes"); }),
        bouton(t("push.desactiver"), desactiverPush),
      );
    else remplacer(actions, h("p", { class: "discret petit" }, e === "refuse" ? t("push.refuse") : t("push.indisponible")));
  };
  void rafraichir();
  return section(t("push.section"), "alerte", h("p", { class: "discret petit" }, t("push.aide")), statut, actions);
}

// ----------------------------------------------------------------- Unités

function sectionUnites(): HTMLElement {
  let unites: string[] = [];
  try {
    unites = JSON.parse(etat.reglages.unites ?? "[]");
  } catch {
    unites = [];
  }
  const zone = h("textarea", { rows: "4", disabled: !peut("admin"), props: { value: unites.join("\n") } });
  const enregistrer = h("button", { class: "btn btn-primaire" }, t("commun.enregistrer"));
  enregistrer.addEventListener("click", () =>
    void occupe(enregistrer, async () => {
      const liste = [...new Set(zone.value.split(/[\n,;]+/).map((s) => s.trim()).filter(Boolean))];
      etat.reglages = await api("PUT", "/reglages", { unites: JSON.stringify(liste) });
      bus.emit("reglages");
      toast(t("reglages.enregistres"), "succes");
    }),
  );
  return section(t("reglages.unites"), "stock", champ(t("reglages.unites_liste"), zone, t("reglages.unites_aide")), peut("admin") ? h("div", { class: "actions" }, enregistrer) : null);
}

// ------------------------------------------- Catégories et emplacements

function sectionReferentiel<T extends Categorie | Emplacement>(type: "categories" | "emplacements"): HTMLElement {
  const estCategorie = type === "categories";
  const zone = h("div", { class: "liste-referentiel" });

  const formulaire = (element: T | null) => {
    const nom = h("input", { type: "text", maxlength: "100", required: true, props: { value: element?.nom ?? "" } });
    const couleur = h("input", { type: "color", props: { value: (element as Categorie | null)?.couleur ?? "#0f766e" } });
    const description = h("input", { type: "text", maxlength: "500", props: { value: (element as Emplacement | null)?.description ?? "" } });
    const ok = h("button", { class: "btn btn-primaire", type: "submit" }, t("commun.enregistrer"));
    const f = fenetre(
      element ? t(`reglages.modifier_${type}`) : t(`reglages.nouveau_${type}`),
      h(
        "form",
        {
          on: {
            submit: (e) => {
              e.preventDefault();
              void occupe(ok, async () => {
                const corps = estCategorie ? { nom: nom.value, couleur: couleur.value } : { nom: nom.value, description: description.value };
                if (element) await api("PUT", `/${type}/${element.id}`, corps);
                else await api("POST", `/${type}`, corps);
                await chargerReferentiels();
                f.fermer();
              });
            },
          },
        },
        champ(t("reglages.nom"), nom),
        estCategorie ? champ(t("reglages.couleur"), couleur) : champ(t("reglages.description"), description),
        h("div", { class: "actions" }, ok),
      ),
    );
  };

  const afficher = () => {
    const elements = (estCategorie ? etat.categories : etat.emplacements) as T[];
    remplacer(
      zone,
      elements.length
        ? elements.map((el) =>
            h(
              "div",
              { class: "ligne-referentiel" },
              estCategorie ? h("span", { class: "pastille", style: `--c:${/^#[0-9a-f]{6}$/i.test((el as Categorie).couleur) ? (el as Categorie).couleur : "#64748b"}` }, el.nom) : h("span", null, h("strong", null, el.nom), (el as Emplacement).description ? h("span", { class: "discret petit" }, ` — ${(el as Emplacement).description}`) : null),
              h(
                "span",
                { class: "actions-ligne" },
                h("a", { class: "btn-icone", href: `#/stock?${estCategorie ? "categorie_id" : "emplacement_id"}=${el.id}`, "aria-label": t("reglages.voir_produits"), title: t("reglages.voir_produits") }, icone("recherche")),
                peut("utilisateur") ? h("button", { class: "btn-icone", "aria-label": t("commun.modifier"), on: { click: () => formulaire(el) } }, icone("modifier")) : null,
                peut("admin")
                  ? h(
                      "button",
                      {
                        class: "btn-icone",
                        "aria-label": t("commun.supprimer"),
                        on: {
                          click: async () => {
                            if (!(await confirmer(t(`reglages.supprimer_${type}`, { nom: el.nom }), t("commun.supprimer"), true))) return;
                            try {
                              await api("DELETE", `/${type}/${el.id}`);
                              await chargerReferentiels();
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
          )
        : h("p", { class: "discret" }, t(`reglages.aucun_${type}`)),
    );
  };
  afficher();
  const desabonner = bus.on("referentiels", () => (zone.isConnected ? afficher() : desabonner()));
  return section(
    t(`reglages.${type}`),
    estCategorie ? "etiquette" : "stock",
    zone,
    peut("utilisateur") ? h("button", { class: "btn btn-petit", on: { click: () => formulaire(null) } }, icone("plus"), t(`reglages.ajouter_${type}`)) : null,
  );
}

// ------------------------------------------------- Connexion des appareils

function sectionConnexion(): HTMLElement {
  const zone = h("div", { class: "connexion-appareils" }, t("commun.chargement"));
  api<InfoConnexion>("GET", "/connexion-info")
    .then((info) => {
      const [principale, ...autres] = info.adresses;
      remplacer(
        zone,
        h("p", null, t("reglages.connexion_intro")),
        principale
          ? h(
              "div",
              { class: "qr-connexion" },
              chargerImage(h("img", { alt: t("reglages.qr_connexion"), class: "qr" }), `/qr.svg${requete({ texte: principale.qr, taille: 260 })}`),
              h("div", null, h("strong", { class: "url-connexion" }, principale.url), h("p", { class: "discret petit" }, t("reglages.connexion_qr_aide"))),
            )
          : null,
        autres.length
          ? h("details", null, h("summary", null, t("reglages.autres_adresses")), h("ul", null, autres.map((a) => h("li", null, h("code", null, a.url)))))
          : null,
        info.empreinte
          ? h("p", { class: "petit" }, t("reglages.empreinte"), h("br"), h("code", { class: "empreinte" }, empreinteLisible(info.empreinte)))
          : null,
        h("p", { class: "discret petit" }, t("reglages.connexion_https_aide")),
      );
    })
    .catch((e) => remplacer(zone, String(e?.message ?? e)));
  return section(t("reglages.connexion"), "wifi", zone);
}

// -------------------------------------------------------- Import / export

// --------------------------------------------------------- Postes de scan

export interface PosteScan {
  id: number;
  nom: string;
  utilisateur_id: number;
  utilisateur: string;
  jeton: string;
  urls: string[];
}

/** Lien d'un poste (première adresse du serveur, sinon l'adresse de cette page). */
export function lienPoste(p: PosteScan): string {
  return p.urls[0] ?? `${window.location.origin}/#/telecommande/${p.jeton}`;
}

/** Imprime une affiche A4 : grand QR code + consignes. */
async function imprimerPoste(p: PosteScan): Promise<void> {
  const lien = lienPoste(p);
  const img = h("img", { class: "qr-affiche", alt: "" });
  img.src = await urlImage(`/qr.svg${requete({ texte: lien, taille: 1000 })}`);
  await new Promise((r) => {
    if (img.complete) r(null);
    img.onload = r;
    img.onerror = r;
  });
  document.getElementById("zone-impression")?.remove();
  const zone = h(
    "div",
    { id: "zone-impression", class: "affiche-poste" },
    h("div", { class: "affiche-entreprise" }, etat.reglages.nom_entreprise || "Scantock"),
    h("h1", null, p.nom),
    img,
    h("p", { class: "affiche-consigne" }, t("postes.affiche_consigne")),
    h("ol", null, h("li", null, t("postes.affiche_etape1")), h("li", null, t("postes.affiche_etape2")), h("li", null, t("postes.affiche_etape3"))),
    h("p", { class: "affiche-lien" }, lien),
  );
  document.body.appendChild(zone);
  document.body.classList.add("impression");
  const nettoyer = () => {
    document.body.classList.remove("impression");
    zone.remove();
    window.removeEventListener("afterprint", nettoyer);
  };
  window.addEventListener("afterprint", nettoyer);
  window.print();
  setTimeout(nettoyer, 60000);
}

/** Imprime une planche A4 : un QR code par catégorie (ouvre la liste de la catégorie). */
async function imprimerCategoriesPoste(p: PosteScan): Promise<void> {
  const lien = lienPoste(p);
  const categories = etat.categories;
  if (!categories.length) {
    toast(t("postes.cat_aucune"), "info");
    return;
  }
  // Chaque QR mène à la liste des articles de la catégorie, sur le téléphone.
  const cartes = await Promise.all(
    categories.map(async (c) => {
      const img = h("img", { class: "qr-cat", alt: "" });
      img.src = await urlImage(`/qr.svg${requete({ texte: `${lien}/categorie/${c.id}`, taille: 600 })}`);
      await new Promise((r) => {
        if (img.complete) r(null);
        img.onload = r;
        img.onerror = r;
      });
      return h(
        "div",
        { class: "carte-cat-qr" },
        h("div", { class: "cat-qr-nom" }, h("span", { class: "pastille", props: { style: `background:${c.couleur}` } }), c.nom),
        img,
      );
    }),
  );
  document.getElementById("zone-impression")?.remove();
  const zone = h(
    "div",
    { id: "zone-impression", class: "feuille-categories" },
    h("div", { class: "cat-entete" }, h("strong", null, etat.reglages.nom_entreprise || "Scantock"), h("span", null, t("postes.cat_titre_feuille"))),
    h("div", { class: "grille-cat-qr" }, cartes),
    h("p", { class: "affiche-consigne petit" }, t("postes.cat_consigne")),
  );
  document.body.appendChild(zone);
  document.body.classList.add("impression");
  const nettoyer = () => {
    document.body.classList.remove("impression");
    zone.remove();
    window.removeEventListener("afterprint", nettoyer);
  };
  window.addEventListener("afterprint", nettoyer);
  window.print();
  setTimeout(nettoyer, 60000);
}

function sectionPostesScan(): HTMLElement {
  const liste_ = h("div", { class: "liste-postes" }, t("commun.chargement"));
  const nom = h("input", { type: "text", maxlength: "80", placeholder: t("postes.nom_exemple"), autocomplete: "off" });
  const auteur = h("select", { "aria-label": t("postes.utilisateur") });
  const creer = h("button", { class: "btn btn-primaire", type: "submit" }, icone("plus"), t("postes.creer"));

  const carte = (p: PosteScan): HTMLElement => {
    const lien = lienPoste(p);
    const imprimer = h("button", { class: "btn btn-primaire" }, icone("imprimer"), t("postes.imprimer"));
    imprimer.addEventListener("click", () => void occupe(imprimer, () => imprimerPoste(p)));
    const imprimerCat = h("button", { class: "btn" }, icone("etiquette"), t("postes.cat_imprimer"));
    imprimerCat.addEventListener("click", () => void occupe(imprimerCat, () => imprimerCategoriesPoste(p)));
    const copier = h("button", { class: "btn" }, t("postes.copier"));
    copier.addEventListener("click", () =>
      void occupe(copier, async () => {
        await navigator.clipboard.writeText(lien);
        toast(t("postes.copie"), "succes");
      }),
    );
    const renouveler = h("button", { class: "btn" }, t("postes.renouveler"));
    renouveler.addEventListener("click", () =>
      void occupe(renouveler, async () => {
        if (!(await confirmer(t("postes.renouveler_confirmer", { nom: p.nom }), t("postes.renouveler"), true))) return;
        await api("POST", `/postes-scan/${p.id}/renouveler`);
        charger();
      }),
    );
    const supprimer = h("button", { class: "btn btn-danger" }, icone("supprimer"), t("commun.supprimer"));
    supprimer.addEventListener("click", () =>
      void occupe(supprimer, async () => {
        if (!(await confirmer(t("postes.supprimer_confirmer", { nom: p.nom }), t("commun.supprimer"), true))) return;
        await api("DELETE", `/postes-scan/${p.id}`);
        charger();
      }),
    );
    return h(
      "div",
      { class: "poste-scan" },
      chargerImage(h("img", { class: "qr", alt: t("postes.qr", { nom: p.nom }) }), `/qr.svg${requete({ texte: lien, taille: 240 })}`),
      h(
        "div",
        { class: "poste-infos" },
        h("strong", null, p.nom),
        h("div", { class: "discret petit" }, t("postes.au_nom_de", { nom: p.utilisateur })),
        h("code", { class: "url-poste" }, lien),
        h("div", { class: "ligne wrap" }, imprimer, imprimerCat, copier, renouveler, supprimer),
      ),
    );
  };

  const charger = () => {
    api<PosteScan[]>("GET", "/postes-scan")
      .then((postes) => remplacer(liste_, postes.length ? postes.map(carte) : h("p", { class: "discret" }, t("postes.aucun"))))
      .catch((e) => remplacer(liste_, String(e?.message ?? e)));
  };
  api<Utilisateur[]>("GET", "/utilisateurs")
    .then((us) => {
      remplacer(
        auteur,
        us
          .filter((u) => u.role !== "lecture")
          .map((u) => {
            const o = h("option", { value: String(u.id) }, u.nom);
            if (u.id === etat.utilisateur?.id) o.selected = true;
            return o;
          }),
      );
    })
    .catch(toastErreur);
  charger();

  return section(
    t("postes.titre"),
    "qr",
    h("p", { class: "discret petit" }, t("postes.intro")),
    liste_,
    h(
      "form",
      {
        class: "formulaire-poste",
        on: {
          submit: (e) => {
            e.preventDefault();
            void occupe(creer, async () => {
              await api("POST", "/postes-scan", { nom: nom.value, utilisateur_id: Number(auteur.value) || null });
              nom.value = "";
              charger();
            });
          },
        },
      },
      h("div", { class: "grille-2" }, champ(t("postes.nom"), nom), champ(t("postes.utilisateur"), auteur, t("postes.utilisateur_aide"))),
      h("div", { class: "actions gauche" }, creer),
    ),
    h("p", { class: "discret petit" }, t("postes.ip_fixe")),
  );
}


function sectionEchanges(): HTMLElement {
  const exportExcel = h("button", { class: "btn btn-primaire" }, icone("telecharger"), t("reglages.export_excel"));
  exportExcel.addEventListener("click", () => void telechargerFichier(exportExcel, "/export.xlsx", "scantock-stock.xlsx", t("reglages.export_excel_contenu")));
  const exportProduits = h("button", { class: "btn" }, icone("telecharger"), t("reglages.export_produits"));
  exportProduits.addEventListener("click", () => void telechargerFichier(exportProduits, "/export.csv", "scantock-produits.csv", t("reglages.export_produits_contenu")));
  const exportMouvements = h("button", { class: "btn" }, icone("telecharger"), t("reglages.export_mouvements"));
  exportMouvements.addEventListener("click", () => void telechargerFichier(exportMouvements, "/export-mouvements.csv?limite=100000", "scantock-mouvements.csv", t("reglages.export_mouvements_contenu")));

  const fichier = h("input", { type: "file", accept: ".csv,text/csv,text/plain", hidden: true });
  const importer = h("button", { class: "btn", on: { click: () => fichier.click() } }, icone("envoyer"), t("reglages.import_csv"));
  fichier.addEventListener("change", () => {
    const f = fichier.files?.[0];
    fichier.value = "";
    if (!f) return;
    void occupe(importer, async () => {
      const r = await apiFichier<RapportImport>("POST", "/import.csv", f, "text/csv");
      fenetre(
        t("reglages.import_resultat"),
        h(
          "div",
          null,
          h("p", null, t("reglages.import_resume", { crees: r.crees, modifies: r.modifies, ignores: r.ignores })),
          r.erreurs.length
            ? h("div", null, h("p", { class: "erreur" }, t("reglages.import_erreurs", { n: r.erreurs.length })), h("ul", { class: "liste-erreurs" }, r.erreurs.slice(0, 200).map((e) => h("li", null, e))))
            : null,
        ),
      );
    });
  });
  return section(
    t("reglages.echanges"),
    "telecharger",
    h("p", { class: "discret petit" }, t("reglages.echanges_aide")),
    peut("utilisateur") ? h("div", { class: "ligne wrap" }, h("button", { class: "btn btn-primaire", on: { click: () => allerA("import") } }, icone("envoyer"), t("import.bouton_reglages"))) : null,
    h("div", { class: "ligne wrap" }, exportExcel, exportProduits, exportMouvements, peut("utilisateur") ? importer : null, fichier),
    h("p", { class: "discret petit" }, t("reglages.export_excel_aide")),
    h("details", null, h("summary", null, t("reglages.format_csv")), h("p", { class: "petit" }, t("reglages.format_csv_detail")), h("pre", { class: "exemple" }, "code;nom;categorie;emplacement;unite;quantite;seuil_min;prix_achat\n3017620422003;Pâte à tartiner;Épicerie;Réserve;pièce;12;3;2,49")),
  );
}

// ----------------------------------------------------------- Sauvegarde

function sectionSauvegarde(): HTMLElement {
  const sauver = h("button", { class: "btn btn-primaire" }, icone("telecharger"), t("reglages.sauvegarder"));
  sauver.addEventListener("click", () => void telechargerFichier(sauver, "/backup", "scantock-sauvegarde.db", t("reglages.sauvegarde_contenu")));
  const fichier = h("input", { type: "file", accept: ".db,.sqlite,.sqlite3,application/octet-stream", hidden: true });
  const restaurer = h("button", { class: "btn btn-danger", on: { click: () => fichier.click() } }, icone("envoyer"), t("reglages.restaurer"));
  fichier.addEventListener("change", async () => {
    const f = fichier.files?.[0];
    fichier.value = "";
    if (!f) return;
    if (!(await confirmer(t("reglages.restaurer_confirmer", { nom: f.name }), t("reglages.restaurer"), true))) return;
    await occupe(restaurer, async () => {
      await apiFichier("POST", "/restore", f, "application/octet-stream");
      toast(t("reglages.restauration_ok"), "succes", 6000);
      fermerSession();
      setTimeout(() => window.location.reload(), 1500);
    });
  });
  const auto = h("div", { class: "sauvegardes-auto" });
  void Promise.all([
    api<{ dossier: string; sauvegardes: { nom: string; date: string; octets: number }[] }>("GET", "/sauvegardes"),
    estTauri && !estMobileTauri ? natif.infoServeurLocal().catch(() => null) : Promise.resolve(null),
  ])
    .then(([{ dossier, sauvegardes: liste }, local]) => {
      // Le bouton « Ouvrir le dossier » n'a de sens que sur le PC qui héberge le serveur.
      const ouvrirDossier = local
        ? h("button", { class: "btn btn-petit", type: "button", on: { click: () => void natif.ouvrirFichier(dossier, false).catch(toastErreur) } }, t("reglages.sauvegardes_ouvrir_dossier"))
        : null;
      remplacer(
        auto,
        h("h3", null, t("reglages.sauvegardes_auto")),
        h("p", { class: "discret petit" }, t("reglages.sauvegardes_auto_aide")),
        h(
          "div",
          { class: "emplacement-sauvegardes" },
          h("span", { class: "discret petit" }, local ? t("reglages.sauvegardes_dossier") : t("reglages.sauvegardes_dossier_serveur")),
          h("code", { class: "chemin-fichier" }, dossier),
          ouvrirDossier,
        ),
        liste.length
          ? liste.map((b) => {
              const jour = new Date(`${b.date}T12:00:00`).toLocaleDateString("fr-FR", { weekday: "long", day: "numeric", month: "long" });
              const telecharger = h("button", { class: "btn btn-petit", type: "button" }, icone("telecharger"), t("reglages.telecharger"));
              // Nom déjà daté : on n'y ajoute pas l'heure du téléchargement.
              telecharger.addEventListener("click", () => void telechargerFichier(telecharger, `/sauvegardes/${encodeURIComponent(b.nom)}`, `scantock-${b.nom}`, t("reglages.sauvegarde_auto_contenu", { jour }), false));
              const bouton = h("button", { class: "btn btn-petit btn-danger", type: "button" }, t("reglages.restaurer_celle_ci"));
              bouton.addEventListener("click", async () => {
                if (!(await confirmer(t("reglages.restaurer_confirmer", { nom: jour }), t("reglages.restaurer"), true))) return;
                await occupe(bouton, async () => {
                  await api("POST", `/sauvegardes/${encodeURIComponent(b.nom)}/restaurer`);
                  toast(t("reglages.restauration_ok"), "succes", 6000);
                  fermerSession();
                  setTimeout(() => window.location.reload(), 1500);
                });
              });
              return h("div", { class: "ligne wrap ligne-sauvegarde" }, h("span", null, `${jour} · ${tailleLisible(b.octets)}`), telecharger, bouton);
            })
          : h("p", { class: "discret petit" }, t("reglages.sauvegardes_auto_aucune")),
      );
    })
    .catch(() => undefined);
  return section(
    t("reglages.sauvegarde"),
    "serveur",
    h("p", { class: "discret petit" }, t("reglages.sauvegarde_aide")),
    h("div", { class: "ligne wrap" }, sauver, restaurer, fichier),
    auto,
  );
}

// ---------------------------------------------------------- Application

function sectionApplication(): HTMLElement {
  const zone = h("div");
  void natif.lireConfig().then((c) => {
    remplacer(
      zone,
      h("p", null, c.mode === "serveur" ? t("reglages.app_mode_serveur") : t("reglages.app_mode_client", { url: c.url ?? "" })),
      c.mode === "client" && empreinteEpinglee() ? h("p", { class: "petit" }, t("reglages.empreinte_epinglee"), h("br"), h("code", { class: "empreinte" }, empreinteLisible(empreinteEpinglee()!))) : null,
      (() => {
        const bascule = h("input", { type: "checkbox", props: { checked: notifsRuptureActives() } });
        bascule.addEventListener("change", () => definirNotifsRupture(bascule.checked));
        return h(
          "label",
          { class: "case" },
          bascule,
          h("span", null, t("reglages.notifs_rupture"), h("br"), h("small", { class: "discret" }, t("reglages.notifs_rupture_aide"))),
        );
      })(),
      !estMobileTauri
        ? (() => {
            const auto = h("input", { type: "checkbox" });
            void natif.demarrageAuto().then((v) => (auto.checked = v)).catch(() => undefined);
            auto.addEventListener("change", () => void natif.definirDemarrageAuto(auto.checked).catch(() => undefined));
            return h("label", { class: "case" }, auto, h("span", null, t("reglages.demarrage_auto"), h("br"), h("small", { class: "discret" }, t("reglages.demarrage_auto_aide"))));
          })()
        : null,
      h(
        "button",
        {
          class: "btn",
          on: {
            click: async () => {
              if (!(await confirmer(t("reglages.changer_mode_confirmer")))) return;
              try {
                if (c.mode === "serveur") await natif.arreterServeur();
              } catch {
                /* déjà arrêté */
              }
              await natif.ecrireConfig({ mode: null, url: null, empreinte: null });
              fermerSession();
              window.location.reload();
            },
          },
        },
        t("reglages.changer_mode"),
      ),
    );
  });
  return section(t("reglages.application"), "serveur", zone);
}

// ---------------------------------------------------------- Mises à jour

interface EtatMaj {
  version: string;
  commit: string;
  depot: string;
  derniere: { commit: string; message: string; date: string } | null;
  erreur: string | null;
  a_jour: boolean | null;
  demande_en_attente: string | null;
  dernier_resultat: { date: string; succes: boolean; message: string; version: string } | null;
}

/** Vérification des mises à jour et lancement depuis la page. */
function sectionMisesAJour(): HTMLElement {
  const zone = h("div", { class: "zone-maj" }, t("commun.chargement"));
  const etatSuivi = h("p", { class: "statut-maj", role: "status" });
  const verifier = h("button", { class: "btn" }, t("maj.verifier"));
  const lancer = h("button", { class: "btn btn-primaire" }, t("maj.lancer"));
  let commitInitial: string | null = null;
  let suivi: ReturnType<typeof setInterval> | undefined;
  const court = (c: string) => (c ? c.slice(0, 7) : "");

  const afficher = (e: EtatMaj) => {
    commitInitial ??= e.commit;
    const badge =
      e.a_jour === true
        ? h("span", { class: "badge-maj ok" }, "✓ ", t("maj.a_jour"))
        : e.a_jour === false
          ? h("span", { class: "badge-maj nouveau" }, "⬆ ", t("maj.disponible"))
          : null;
    const r = e.dernier_resultat;
    remplacer(
      zone,
      h(
        "dl",
        { class: "details" },
        h("dt", null, t("maj.installee")),
        h("dd", null, e.commit ? `${e.version} (${court(e.commit)})` : `${e.version} — ${t("maj.code_inconnu")}`),
        h("dt", null, t("maj.sur_github")),
        h(
          "dd",
          null,
          e.derniere
            ? [h("strong", null, court(e.derniere.commit)), " — ", e.derniere.message, h("br"), h("span", { class: "discret petit" }, dateHeure(e.derniere.date))]
            : h("span", { class: "erreur" }, e.erreur ?? "—"),
        ),
        r ? h("dt", null, t("maj.derniere_maj")) : null,
        r ? h("dd", null, r.succes ? "✓ " : "✗ ", r.message, h("br"), h("span", { class: "discret petit" }, dateHeure(r.date))) : null,
      ),
      badge,
    );
    lancer.hidden = e.a_jour === true;
  };

  const charger = async (): Promise<EtatMaj | null> => {
    try {
      const e = await api<EtatMaj>("GET", "/mise-a-jour");
      afficher(e);
      return e;
    } catch (err) {
      remplacer(zone, h("p", { class: "erreur" }, String((err as Error)?.message ?? err)));
      return null;
    }
  };

  /** Suit la mise à jour : le serveur redémarre, puis la page se recharge sur la nouvelle version. */
  const suivre = (debut: number) => {
    clearInterval(suivi);
    suivi = setInterval(async () => {
      if (!zone.isConnected) return clearInterval(suivi);
      const ecoule = (Date.now() - debut) / 1000;
      let e: EtatMaj;
      try {
        e = await api<EtatMaj>("GET", "/mise-a-jour");
      } catch {
        // Serveur en cours de redémarrage.
        remplacer(etatSuivi, h("span", { class: "spinner" }), t("maj.redemarrage"));
        return;
      }
      afficher(e);
      if (commitInitial && e.commit && e.commit !== commitInitial) {
        clearInterval(suivi);
        remplacer(etatSuivi, "✓ ", t("maj.terminee"));
        setTimeout(() => window.location.reload(), 2500);
        return;
      }
      const r = e.dernier_resultat;
      if (r && new Date(r.date).getTime() > debut - 5000 && !e.demande_en_attente) {
        // Le programme de mise à jour a répondu (déjà à jour, échec de compilation…).
        clearInterval(suivi);
        remplacer(etatSuivi, r.succes ? "✓ " : "✗ ", r.message);
        return;
      }
      if (e.demande_en_attente && ecoule > 180) {
        clearInterval(suivi);
        remplacer(etatSuivi, h("span", { class: "erreur" }, t("maj.pas_pris_en_charge")));
        return;
      }
      remplacer(etatSuivi, h("span", { class: "spinner" }), e.demande_en_attente ? t("maj.en_attente") : t("maj.en_cours"));
    }, 5000);
  };

  verifier.addEventListener("click", () => void occupe(verifier, async () => void (await charger())));
  lancer.addEventListener("click", () =>
    void occupe(lancer, async () => {
      if (!(await confirmer(t("maj.confirmer"), t("maj.lancer")))) return;
      await api("POST", "/mise-a-jour");
      remplacer(etatSuivi, h("span", { class: "spinner" }), t("maj.en_attente"));
      suivre(Date.now());
    }),
  );
  void charger();
  return section(
    t("maj.titre"),
    "telecharger",
    zone,
    h("div", { class: "actions gauche" }, verifier, lancer),
    etatSuivi,
    h("p", { class: "discret petit" }, t("maj.aide")),
  );
}

// ------------------------------------------------------------- À propos

function sectionAPropos(): HTMLElement {
  const zone = h("p", { class: "discret petit" });
  void api<Statut>("GET", "/statut").then((s) => remplacer(zone, t("reglages.version", { version: s.version, serveur: urlServeur() })));
  return section(
    t("reglages.a_propos"),
    "stock",
    h("p", null, t("reglages.a_propos_texte")),
    h(
      "div",
      { class: "ligne wrap" },
      h("button", { class: "btn btn-primaire", type: "button", on: { click: () => lancerTutoriel() } }, icone("aide"), t("tuto.revoir_bouton")),
      h("button", { class: "btn", type: "button", on: { click: ouvrirGuidePdf } }, icone("telecharger"), t("tuto.guide_pdf")),
    ),
    zone,
    h("a", { href: "https://github.com/hugu641/Scantock", target: "_blank", rel: "noopener noreferrer", class: "lien" }, "github.com/hugu641/Scantock"),
  );
}

export function pageReglages(conteneur: HTMLElement, _p: Parametres): void {
  conteneur.appendChild(
    h(
      "div",
      { class: "page" },
      h("div", { class: "entete-page" }, h("h1", null, t("nav.reglages"))),
      h(
        "div",
        { class: "grille-reglages" },
        sectionEntreprise(),
        peut("admin") ? sectionAlertes() : null,
        peut("admin") ? sectionIa() : null,
        sectionApparence(),
        !estTauri && pushPossible() ? sectionPush() : null,
        sectionConnexion(),
        peut("admin") ? sectionPostesScan() : null,
        sectionReferentiel<Categorie>("categories"),
        sectionReferentiel<Emplacement>("emplacements"),
        sectionUnites(),
        sectionEchanges(),
        peut("admin") ? sectionSauvegarde() : null,
        peut("admin") && !estTauri ? sectionMisesAJour() : null,
        estTauri ? sectionApplication() : null,
        sectionAPropos(),
      ),
    ),
  );
}
