// Lecteur de codes par la caméra du navigateur.
//
// - Caméra arrière en haute résolution, mise au point automatique continue,
//   lampe torche et zoom quand le téléphone le permet, choix de la caméra.
// - Décodage par le détecteur natif du téléphone (Chrome Android) s'il existe,
//   sinon par ZXing compilé en WebAssembly, servi localement (aucun CDN).

/** Résultat minimal d'un détecteur (API BarcodeDetector). */
interface Detection {
  rawValue: string;
  boundingBox?: { x: number; y: number; width: number; height: number };
}

interface Detecteur {
  detect(source: HTMLVideoElement | HTMLCanvasElement): Promise<Detection[]>;
}

/** Formats recherchés : QR codes et codes-barres usuels du commerce et de l'industrie. */
const FORMATS = [
  "qr_code",
  "ean_13",
  "ean_8",
  "upc_a",
  "upc_e",
  "code_128",
  "code_39",
  "code_93",
  "codabar",
  "itf",
  "data_matrix",
  "aztec",
  "pdf417",
];

let detecteurPromis: Promise<Detecteur> | null = null;

/** Crée le détecteur une seule fois (le moteur WebAssembly est lourd à charger). */
export function obtenirDetecteur(): Promise<Detecteur> {
  detecteurPromis ??= (async () => {
    // 1. Détecteur natif (rapide, très fiable), s'il gère les formats voulus.
    const Natif = (window as unknown as { BarcodeDetector?: { new (o: { formats: string[] }): Detecteur; getSupportedFormats(): Promise<string[]> } })
      .BarcodeDetector;
    if (Natif) {
      try {
        const geres = await Natif.getSupportedFormats();
        const formats = FORMATS.filter((f) => geres.includes(f));
        if (formats.includes("qr_code") && formats.includes("ean_13") && formats.includes("code_128")) {
          return new Natif({ formats });
        }
      } catch {
        /* détecteur natif inutilisable : on passe à ZXing */
      }
    }
    // 2. ZXing en WebAssembly, chargé à la demande depuis le serveur Scantock.
    const [{ BarcodeDetector, prepareZXingModule }, { default: urlWasm }] = await Promise.all([
      import("barcode-detector/ponyfill"),
      import("zxing-wasm/reader/zxing_reader.wasm?url"),
    ]);
    prepareZXingModule({
      overrides: {
        locateFile: (chemin: string, prefixe: string) => (chemin.endsWith(".wasm") ? urlWasm : prefixe + chemin),
      },
      fireImmediately: true,
    });
    return new BarcodeDetector({ formats: FORMATS as never }) as unknown as Detecteur;
  })();
  detecteurPromis.catch(() => (detecteurPromis = null));
  return detecteurPromis;
}

/** Contrôles avancés de la caméra (absents des types DOM standard). */
interface Capacites extends MediaTrackCapabilities {
  torch?: boolean;
  zoom?: { min: number; max: number; step: number };
  focusMode?: string[];
}

export interface Camera {
  video: HTMLVideoElement;
  piste: MediaStreamTrack;
  capacites: Capacites;
  arreter: () => void;
}

/** Mots désignant une caméra arrière dans les libellés des navigateurs. */
const ARRIERE = /back|rear|arri[eè]re|environment|r[uü]ck/i;

/**
 * Choisit la caméra arrière principale. Sur beaucoup de téléphones, la caméra
 * proposée par défaut est l'ultra grand-angle, qui ne fait pas la mise au point
 * de près : la principale est généralement celle numérotée « 0 ».
 */
async function cameraPrincipale(): Promise<string | null> {
  const appareils = (await navigator.mediaDevices.enumerateDevices()).filter((d) => d.kind === "videoinput");
  const arriere = appareils.filter((d) => ARRIERE.test(d.label));
  if (arriere.length < 2) return null;
  const principale = arriere.find((d) => /\b0\b|camera2 0|camera 0/i.test(d.label)) ?? arriere[0];
  return principale.deviceId || null;
}

/** Liste des caméras (pour le bouton « changer de caméra »). */
export async function cameras(): Promise<MediaDeviceInfo[]> {
  return (await navigator.mediaDevices.enumerateDevices()).filter((d) => d.kind === "videoinput");
}

/** Ouvre la caméra (arrière par défaut) en haute résolution. */
export async function ouvrirCamera(video: HTMLVideoElement, deviceId?: string): Promise<Camera> {
  const contraintes = (id?: string): MediaStreamConstraints => ({
    audio: false,
    video: {
      ...(id ? { deviceId: { exact: id } } : { facingMode: { ideal: "environment" } }),
      width: { ideal: 1920 },
      height: { ideal: 1080 },
      frameRate: { ideal: 30 },
    },
  });
  let flux = await navigator.mediaDevices.getUserMedia(contraintes(deviceId));
  // Premier lancement : les libellés ne sont connus qu'après l'autorisation ;
  // on bascule alors sur la caméra arrière principale si besoin.
  if (!deviceId) {
    try {
      const principale = await cameraPrincipale();
      const actuelle = flux.getVideoTracks()[0]?.getSettings().deviceId;
      if (principale && principale !== actuelle) {
        flux.getTracks().forEach((p) => p.stop());
        flux = await navigator.mediaDevices.getUserMedia(contraintes(principale));
      }
    } catch {
      /* on garde la caméra obtenue */
    }
  }
  const piste = flux.getVideoTracks()[0];
  const capacites = ((piste.getCapabilities?.() ?? {}) as Capacites);
  // Mise au point automatique continue (indispensable pour lire de près).
  if (capacites.focusMode?.includes("continuous")) {
    await piste.applyConstraints({ advanced: [{ focusMode: "continuous" } as MediaTrackConstraintSet] }).catch(() => undefined);
  }
  video.srcObject = flux;
  video.setAttribute("playsinline", "");
  video.muted = true;
  await video.play();
  return {
    video,
    piste,
    capacites,
    arreter: () => {
      flux.getTracks().forEach((p) => p.stop());
      video.srcObject = null;
    },
  };
}

/** Allume / éteint la lampe torche. */
export async function torche(camera: Camera, allumee: boolean): Promise<void> {
  await camera.piste.applyConstraints({ advanced: [{ torch: allumee } as MediaTrackConstraintSet] });
}

/** Règle le zoom (si la caméra le permet). */
export async function zoomer(camera: Camera, valeur: number): Promise<void> {
  await camera.piste.applyConstraints({ advanced: [{ zoom: valeur } as MediaTrackConstraintSet] });
}

/** Partie de l'image vidéo (en pixels de la caméra) correspondant au cadre affiché. */
interface Rectangle {
  x: number;
  y: number;
  l: number;
  h: number;
}

/**
 * Convertit le cadre de visée (affiché par-dessus la vidéo) en zone de l'image de la
 * caméra, en tenant compte du recadrage `object-fit: cover`. `null` si impossible.
 */
export function zoneDuCadre(video: HTMLVideoElement, cadre: HTMLElement): Rectangle | null {
  const vl = video.videoWidth;
  const vh = video.videoHeight;
  const rv = video.getBoundingClientRect();
  const rc = cadre.getBoundingClientRect();
  if (!vl || !vh || !rv.width || !rv.height || !rc.width || !rc.height) return null;
  // Taille de l'image affichée (recadrée pour remplir l'élément vidéo).
  const echelle = Math.max(rv.width / vl, rv.height / vh);
  const decalageX = (rv.width - vl * echelle) / 2;
  const decalageY = (rv.height - vh * echelle) / 2;
  // Petite marge (4 %) pour ne pas rater un code posé tout au bord du cadre.
  const marge = 0.04 * Math.min(rc.width, rc.height);
  const x1 = Math.max(0, (rc.left - marge - rv.left - decalageX) / echelle);
  const y1 = Math.max(0, (rc.top - marge - rv.top - decalageY) / echelle);
  const x2 = Math.min(vl, (rc.right + marge - rv.left - decalageX) / echelle);
  const y2 = Math.min(vh, (rc.bottom + marge - rv.top - decalageY) / echelle);
  if (x2 - x1 < 16 || y2 - y1 < 16) return null;
  return { x: Math.round(x1), y: Math.round(y1), l: Math.round(x2 - x1), h: Math.round(y2 - y1) };
}

/** Durée pendant laquelle un code doit rester visé avant d'être validé. */
export const DUREE_VISEE_MS = 700;

/** État du visage de visée, pour guider l'utilisateur. */
export interface EtatVisee {
  /** « aucun » : rien dans le cadre ; « plusieurs » : trop de codes ; « vise » : un code en cours de validation. */
  etat: "aucun" | "plusieurs" | "vise";
  /** Avancement de la validation, de 0 à 1. */
  progression: number;
}

/**
 * Analyse la vidéo en continu et appelle `surCode` quand UN code est resté
 * visé dans le cadre pendant `DUREE_VISEE_MS` (lecture volontaire : on a le temps
 * de viser, et les codes voisins collés ensemble ne sont pas lus d'un coup).
 * Si `cadre` est fourni, seule la partie de l'image située dans ce cadre est
 * analysée. Si plusieurs codes différents sont dans le cadre, rien n'est validé.
 * Renvoie une fonction d'arrêt.
 */
export function analyser(
  video: HTMLVideoElement,
  detecteur: Detecteur,
  surCode: (code: string) => void,
  cadre?: HTMLElement,
  surEtat?: (e: EtatVisee) => void,
): () => void {
  let actif = true;
  const toile = document.createElement("canvas");
  const contexte = toile.getContext("2d", { willReadFrequently: true });
  /** Image à analyser : l'intérieur du cadre, ou toute la vidéo. */
  const source = (): HTMLVideoElement | HTMLCanvasElement | null => {
    if (!cadre || !contexte) return video;
    const z = zoneDuCadre(video, cadre);
    if (!z) return null;
    if (toile.width !== z.l || toile.height !== z.h) {
      toile.width = z.l;
      toile.height = z.h;
    }
    contexte.drawImage(video, z.x, z.y, z.l, z.h, 0, 0, z.l, z.h);
    return toile;
  };
  let candidat = "";
  let debutVisee = 0;
  let dernierVu = 0;
  let dernierEtat = "";
  const signaler = (e: EtatVisee) => {
    const cle = e.etat + Math.round(e.progression * 20);
    if (cle === dernierEtat) return;
    dernierEtat = cle;
    surEtat?.(e);
  };
  const boucle = async () => {
    while (actif) {
      const debut = performance.now();
      if (video.readyState >= 2 && video.videoWidth > 0) {
        try {
          const image = source();
          const resultats = image ? await detecteur.detect(image) : [];
          const valeurs = [...new Set(resultats.map((r) => r.rawValue).filter(Boolean))];
          const maintenant = performance.now();
          if (valeurs.length > 1) {
            // Plusieurs codes dans le cadre : on ne devine pas lequel est voulu.
            candidat = "";
            signaler({ etat: "plusieurs", progression: 0 });
          } else if (valeurs.length === 1) {
            const v = valeurs[0];
            if (v !== candidat) {
              candidat = v;
              debutVisee = maintenant;
            }
            dernierVu = maintenant;
            const progression = Math.min(1, (maintenant - debutVisee) / DUREE_VISEE_MS);
            signaler({ etat: "vise", progression });
            if (progression >= 1 && actif) {
              surCode(v);
              candidat = "";
              signaler({ etat: "aucun", progression: 0 });
            }
          } else {
            // Une courte perte de lecture (flou, tremblement) ne remet pas à zéro.
            if (candidat && maintenant - dernierVu > 300) candidat = "";
            if (!candidat) signaler({ etat: "aucun", progression: 0 });
          }
        } catch {
          /* image non exploitable : on continue */
        }
      }
      // Au plus ~12 analyses par seconde, pour ménager la batterie.
      const attente = Math.max(0, 80 - (performance.now() - debut));
      await new Promise((r) => setTimeout(r, attente));
    }
  };
  void boucle();
  return () => (actif = false);
}
