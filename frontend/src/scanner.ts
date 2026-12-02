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
  if (estMobileTauri) return scannerNatif(options);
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

/** Scan dans le navigateur (html5-qrcode, chargé à la demande). */
async function scannerNavigateur(options: OptionsScan): Promise<void> {
  const { Html5Qrcode, Html5QrcodeSupportedFormats: F } = await import("html5-qrcode");
  return new Promise<void>((resoudre) => {
    const idVideo = `video-${Date.now()}`;
    const zoneVideo = h("div", { id: idVideo, class: "scan-video" });
    const message = h("div", { class: "scan-message" }, t("scan.visez"));
    const compteur = h("div", { class: "scan-compteur" });
    let nbLus = 0;
    let ferme = false;
    let derniersCodes = new Map<string, number>();
    let traitement = false;
    let lecteur: InstanceType<typeof Html5Qrcode> | null = null;

    const fermer = async () => {
      if (ferme) return;
      ferme = true;
      document.removeEventListener("keydown", surEchap);
      try {
        if (lecteur?.isScanning) await lecteur.stop();
        lecteur?.clear();
      } catch {
        /* déjà arrêté */
      }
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
      zoneVideo,
      h("div", { class: "scan-pied" }, message, compteur, options.rafale ? h("button", { class: "btn btn-primaire", on: { click: fermer } }, t("scan.terminer")) : null),
    );
    document.body.appendChild(fond);
    document.addEventListener("keydown", surEchap);

    // Le lecteur exige que son élément soit déjà dans la page.
    lecteur = new Html5Qrcode(idVideo, {
      verbose: false,
      useBarCodeDetectorIfSupported: true,
      formatsToSupport: [
        F.QR_CODE, F.EAN_13, F.EAN_8, F.UPC_A, F.UPC_E, F.CODE_128, F.CODE_39, F.CODE_93,
        F.CODABAR, F.ITF, F.DATA_MATRIX, F.AZTEC, F.PDF_417,
      ],
    });


    const surLecture = async (texte: string) => {
      if (ferme || traitement) return;
      const code = normaliserCode(texte);
      // Anti-rebond : le même code n'est pas relu pendant 2 s.
      const maintenant = Date.now();
      if ((derniersCodes.get(code) ?? 0) > maintenant - 2000) return;
      derniersCodes.set(code, maintenant);
      traitement = true;
      bip(true);
      try {
        const retour = await options.surCode(code);
        nbLus++;
        if (options.rafale) {
          remplacer(message, retour || code);
          message.className = "scan-message ok";
          remplacer(compteur, t("scan.compteur", { n: nbLus }));
        } else {
          await fermer();
        }
      } catch (e) {
        bip(false);
        remplacer(message, e instanceof Error ? e.message : String(e));
        message.className = "scan-message erreur";
      } finally {
        traitement = false;
      }
    };

    lecteur
      .start(
        { facingMode: "environment" },
        {
          fps: 12,
          // Zone d'analyse large : convient aux QR codes comme aux codes-barres 1D.
          qrbox: (l: number, ht: number) => ({
            width: Math.max(50, Math.floor(l * 0.92)),
            height: Math.max(50, Math.floor(ht * 0.85)),
          }),
          aspectRatio: window.innerHeight > window.innerWidth ? 1.333 : 1.777,
        },
        (texte: string) => void surLecture(texte),
        () => undefined,
      )
      .catch((e: unknown) => {
        remplacer(message, t("scan.camera_impossible", { detail: String((e as Error)?.message ?? e) }));
        message.className = "scan-message erreur";
      });
    // Nettoyage périodique de l'anti-rebond.
    const purge = setInterval(() => {
      if (ferme) clearInterval(purge);
      derniersCodes = new Map([...derniersCodes].filter(([, d]) => d > Date.now() - 5000));
    }, 5000);
  });
}

/** Arrête un scan natif éventuellement en cours (changement de page). */
export function arreterScans(): void {
  if (estMobileTauri) void annulerScanNatif();
}
