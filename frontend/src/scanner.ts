// Lecture des codes : caméra (navigateur ou natif Android) et scanner USB en mode clavier.

import { h, icone, remplacer, toast, toastErreur } from "./dom";
import { t } from "./i18n";
import { estMobileTauri, scanNatif, annulerScanNatif } from "./plateforme";

// ------------------------------------------------------------ Retour sonore

let audio: AudioContext | null = null;

/** Bip court (succès) ou grave (erreur), et vibration si disponible. */
export function bip(succes = true): void {
  try {
    audio ??= new AudioContext();
    const osc = audio.createOscillator();
    const gain = audio.createGain();
    osc.type = "square";
    osc.frequency.value = succes ? 1760 : 220;
    gain.gain.setValueAtTime(0.08, audio.currentTime);
    gain.gain.exponentialRampToValueAtTime(0.0001, audio.currentTime + (succes ? 0.12 : 0.35));
    osc.connect(gain).connect(audio.destination);
    osc.start();
    osc.stop(audio.currentTime + (succes ? 0.12 : 0.35));
  } catch {
    /* audio indisponible */
  }
  try {
    navigator.vibrate?.(succes ? 60 : [80, 60, 80]);
  } catch {
    /* vibration indisponible */
  }
}

// ------------------------------------------------- Correction clavier AZERTY

/** Chiffres tapés par un scanner réglé en QWERTY sur un clavier AZERTY. */
const AZERTY: Record<string, string> = {
  "à": "0", "&": "1", "é": "2", '"': "3", "'": "4", "(": "5", "-": "6", "è": "7", "_": "8", "ç": "9",
};

/**
 * Nettoie un code lu. Si le code n'est composé que de « chiffres AZERTY »
 * (scanner mal configuré), il est converti en chiffres.
 */
export function normaliserCode(brut: string): string {
  const code = brut.replace(/[\u0000-\u001f\u007f]/g, "").trim();
  if (code.length >= 6 && [...code].every((c) => c in AZERTY)) {
    return [...code].map((c) => AZERTY[c]).join("");
  }
  return code;
}

// -------------------------------------------------- Scanner USB (clavier)

/** Un champ de saisie a-t-il le focus (on ne capture pas sa frappe) ? */
function saisieEnCours(cible: EventTarget | null): boolean {
  const el = cible as HTMLElement | null;
  if (!el || el.dataset?.scan === "1") return false;
  return el.isContentEditable || ["INPUT", "TEXTAREA", "SELECT"].includes(el.tagName);
}

/**
 * Détecte la frappe très rapide d'un scanner USB HID terminée par Entrée,
 * même quand aucun champ n'a le focus.
 */
export function ecouterScannerClavier(surCode: (code: string) => void): () => void {
  let tampon = "";
  let dernier = 0;
  let debut = 0;
  const surTouche = (e: KeyboardEvent) => {
    if (saisieEnCours(e.target) || e.ctrlKey || e.metaKey || e.altKey) return;
    const maintenant = performance.now();
    if (maintenant - dernier > 120) {
      tampon = "";
      debut = maintenant;
    }
    dernier = maintenant;
    if (e.key === "Enter") {
      const duree = maintenant - debut;
      // Un humain ne tape pas 4 caractères + Entrée en moins de 40 ms par touche.
      if (tampon.length >= 3 && duree / (tampon.length + 1) < 40) {
        e.preventDefault();
        surCode(normaliserCode(tampon));
      }
      tampon = "";
    } else if (e.key.length === 1) {
      tampon += e.key;
    }
  };
  document.addEventListener("keydown", surTouche, true);
  return () => document.removeEventListener("keydown", surTouche, true);
}

// ------------------------------------------------------------ Caméra

export interface OptionsScan {
  /** Plusieurs scans à la suite sans fermer la caméra. */
  rafale?: boolean;
  titre?: string;
  /**
   * Appelé pour chaque code lu. Peut renvoyer un message affiché sous la vidéo
   * (mode rafale) ; une exception affiche une erreur sans fermer la caméra.
   */
  surCode: (code: string) => Promise<string | void> | string | void;
}

/** La caméra est-elle utilisable dans ce contexte ? */
export function cameraDisponible(): boolean {
  if (estMobileTauri) return true;
  return window.isSecureContext && !!navigator.mediaDevices?.getUserMedia;
}

/** Ouvre le scanner caméra en plein écran. */
export async function scannerCamera(options: OptionsScan): Promise<void> {
  if (estMobileTauri) {
    // Scanner à cadre de visée (celui du navigateur) ; si la caméra de la
    // WebView ne s'ouvre pas, on retombe sur le scanner natif plein écran.
    if (navigator.mediaDevices) {
      let repli = false;
      await scannerNavigateur(options, () => (repli = true));
      if (!repli) return;
    }
    return scannerNatif(options);
  }
  if (!cameraDisponible()) throw new Error(t("scan.https_requis"));
  return scannerNavigateur(options);
}

/** Scan natif Android (plugin Tauri), en boucle pour le mode rafale. */
async function scannerNatif(options: OptionsScan): Promise<void> {
  for (;;) {
    let code: string | null;
    try {
      code = await scanNatif();
    } catch (e) {
      // Annulation par l'utilisateur (bouton retour) : on sort sans erreur.
      const msg = String((e as Error)?.message ?? e);
      if (/cancel|annul/i.test(msg)) return;
      throw e;
    }
    if (!code) return;
    code = normaliserCode(code);
    bip(true);
    try {
      const retour = await options.surCode(code);
      if (retour && options.rafale) toast(retour, "succes", 1500);
    } catch (e) {
      bip(false);
      toastErreur(e);
    }
    if (!options.rafale) return;
  }
}

/** Scan dans le navigateur : caméra haute résolution + détecteur natif ou ZXing. */
async function scannerNavigateur(options: OptionsScan, surEchecCamera?: () => void): Promise<void> {
  const { analyser, cameras, obtenirDetecteur, ouvrirCamera, torche, zoomer } = await import("./lecteur-camera");
  return new Promise<void>((resoudre) => {
    const video = h("video", { class: "scan-flux", playsinline: true, muted: true, autoplay: true });
    const message = h("div", { class: "scan-message" }, t("scan.visez"));
    // Cadre de visée : seuls les codes placés dedans sont lus.
    const viseur = h("div", { class: "scan-viseur", "aria-hidden": "true" });
    const compteur = h("div", { class: "scan-compteur" });
    const controles = h("div", { class: "scan-controles" });
    let nbLus = 0;
    let ferme = false;
    let traitement = false;
    let derniersCodes = new Map<string, number>();
    let camera: Awaited<ReturnType<typeof ouvrirCamera>> | null = null;
    let arreterAnalyse: (() => void) | null = null;
    let indexCamera = -1;

    const fermer = () => {
      if (ferme) return;
      ferme = true;
      document.removeEventListener("keydown", surEchap);
      arreterAnalyse?.();
      camera?.arreter();
      clearInterval(purge);
      fond.remove();
      resoudre();
    };
    const surEchap = (e: KeyboardEvent) => {
      if (e.key === "Escape") fermer();
    };

    const fond = h(
      "div",
      { class: "scan-plein-ecran", role: "dialog", "aria-label": options.titre ?? t("scan.titre") },
      h(
        "div",
        { class: "scan-entete" },
        h("strong", null, options.titre ?? (options.rafale ? t("scan.titre_rafale") : t("scan.titre"))),
        h("button", { class: "btn-icone clair", "aria-label": t("commun.fermer"), on: { click: fermer } }, icone("fermer")),
      ),
      h("div", { class: "scan-video" }, video, viseur),
      h(
        "div",
        { class: "scan-pied" },
        controles,
        message,
        compteur,
        options.rafale ? h("button", { class: "btn btn-primaire", on: { click: fermer } }, t("scan.terminer")) : null,
      ),
    );
    document.body.appendChild(fond);
    document.addEventListener("keydown", surEchap);

    const surLecture = async (texte: string) => {
      if (ferme || traitement) return;
      const code = normaliserCode(texte);
      if (!code) return;
      // Anti-rebond : le même code n'est pas relu pendant 3 s (on a le temps
      // de déplacer le téléphone sur l'article suivant).
      const maintenant = Date.now();
      if ((derniersCodes.get(code) ?? 0) > maintenant - 3000) return;
      derniersCodes.set(code, maintenant);
      traitement = true;
      bip(true);
      fond.classList.add("lu");
      setTimeout(() => fond.classList.remove("lu"), 250);
      try {
        const retour = await options.surCode(code);
        nbLus++;
        if (options.rafale) {
          remplacer(message, retour || code);
          message.className = "scan-message ok";
          remplacer(compteur, t("scan.compteur", { n: nbLus }));
        } else {
          fermer();
        }
      } catch (e) {
        bip(false);
        remplacer(message, e instanceof Error ? e.message : String(e));
        message.className = "scan-message erreur";
      } finally {
        traitement = false;
      }
    };

    /** Boutons selon ce que permet la caméra : lampe, zoom, changement de caméra. */
    const majControles = async () => {
      if (!camera) return;
      const c = camera.capacites;
      const elements: HTMLElement[] = [];
      if (c.torch) {
        let allumee = false;
        const b = h("button", { class: "btn btn-petit scan-bouton", type: "button" }, "🔦 ", t("scan.lampe"));
        b.addEventListener("click", () => {
          allumee = !allumee;
          b.classList.toggle("actif", allumee);
          if (camera) void torche(camera, allumee).catch(() => undefined);
        });
        elements.push(b);
      }
      if (c.zoom && c.zoom.max > c.zoom.min) {
        const curseur = h("input", {
          type: "range",
          class: "scan-zoom",
          "aria-label": t("scan.zoom"),
          min: String(c.zoom.min),
          max: String(Math.min(c.zoom.max, c.zoom.min + 4)),
          step: String(c.zoom.step || 0.1),
          props: { value: String(c.zoom.min) },
        });
        curseur.addEventListener("input", () => {
          if (camera) void zoomer(camera, Number(curseur.value)).catch(() => undefined);
        });
        elements.push(h("label", { class: "scan-zoom-libelle" }, "🔍", curseur));
      }
      const liste = await cameras().catch(() => [] as MediaDeviceInfo[]);
      if (liste.length > 1) {
        const b = h("button", { class: "btn btn-petit scan-bouton", type: "button" }, "🔄 ", t("scan.changer_camera"));
        b.addEventListener("click", () => {
          indexCamera = (Math.max(0, liste.findIndex((d) => d.deviceId === camera?.piste.getSettings().deviceId)) + 1) % liste.length;
          void demarrer(liste[indexCamera].deviceId);
        });
        elements.push(b);
      }
      remplacer(controles, elements);
    };

    const demarrer = async (deviceId?: string) => {
      arreterAnalyse?.();
      camera?.arreter();
      camera = null;
      try {
        const [cam, detecteur] = await Promise.all([ouvrirCamera(video, deviceId), obtenirDetecteur()]);
        if (ferme) {
          cam.arreter();
          return;
        }
        camera = cam;
        arreterAnalyse = analyser(video, detecteur, (c) => void surLecture(c), viseur, (e) => {
          viseur.dataset.etat = e.etat;
          viseur.style.setProperty("--p", String(e.progression));
          // Les messages de résultat (succès / erreur) restent affichés tant qu'on ne vise rien de nouveau.
          if (e.etat === "plusieurs") {
            remplacer(message, t("scan.plusieurs"));
            message.className = "scan-message erreur";
          } else if (e.etat === "vise") {
            remplacer(message, t("scan.maintenez"));
            message.className = "scan-message";
          }
        });
        void majControles();
      } catch (e) {
        if (surEchecCamera && !camera) {
          // Caméra de la WebView indisponible : on laisse l'appelant basculer sur le scanner natif.
          surEchecCamera();
          fermer();
          return;
        }
        remplacer(message, t("scan.camera_impossible", { detail: String((e as Error)?.message ?? e) }));
        message.className = "scan-message erreur";
      }
    };
    void demarrer();

    // Nettoyage périodique de l'anti-rebond.
    const purge = setInterval(() => {
      derniersCodes = new Map([...derniersCodes].filter(([, d]) => d > Date.now() - 5000));
    }, 5000);
  });
}

/** Arrête un scan natif éventuellement en cours (changement de page). */
export function arreterScans(): void {
  if (estMobileTauri) void annulerScanNatif();
}
