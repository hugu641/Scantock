// Types partagés avec l'API (miroir des structures Rust).

export type Role = "admin" | "utilisateur" | "lecture";
export type TypeMouvement = "entree" | "sortie" | "inventaire" | "transfert";

export interface Utilisateur {
  id: number;
  nom: string;
  role: Role;
  cree_le: string;
  /** Accès limité à certains emplacements (jamais pour un admin). */
  restreint?: boolean;
  emplacements?: number[];
}

export interface Categorie {
  id: number;
  nom: string;
  couleur: string;
}

export interface Emplacement {
  id: number;
  nom: string;
  description: string;
}

export interface Champ {
  cle: string;
  valeur: string;
}

export interface Produit {
  id: number;
  code: string;
  codes: string[];
  nom: string;
  description: string;
  categorie_id: number | null;
  categorie_nom: string | null;
  categorie_couleur: string | null;
  emplacement_id: number | null;
  emplacement_nom: string | null;
  unite: string;
  quantite: number;
  seuil_min: number;
  prix_achat: number | null;
  photo: string | null;
  champs: Champ[];
  stock_bas: boolean;
  cree_le: string;
  modifie_le: string;
}

export interface DonneesProduit {
  code?: string | null;
  codes_secondaires?: string[];
  nom: string;
  description?: string;
  categorie_id?: number | null;
  emplacement_id?: number | null;
  unite?: string;
  quantite?: number;
  seuil_min?: number;
  prix_achat?: number | null;
  champs?: Champ[];
}

export interface Mouvement {
  id: number;
  produit_id: number | null;
  produit_nom: string;
  produit_code: string;
  type: TypeMouvement;
  quantite: number;
  stock_avant: number;
  stock_apres: number;
  emplacement_source: string | null;
  emplacement_dest: string | null;
  utilisateur_id: number | null;
  utilisateur_nom: string;
  note: string;
  date: string;
}

export interface PageMouvements {
  total: number;
  mouvements: Mouvement[];
}

export interface TableauDeBord {
  nb_produits: number;
  quantite_totale: number;
  valeur_stock: number;
  nb_stock_bas: number;
  nb_ruptures: number;
  mouvements_aujourdhui: number;
  alertes: Produit[];
  derniers_mouvements: Mouvement[];
}

export interface Statut {
  application: string;
  version: string;
  commit?: string;
  depot?: string;
  initialise: boolean;
  nom_entreprise: string | null;
  logo: string | null;
  utilisateurs: { id: number; nom: string; role: Role }[];
  clients: number;
}

export interface AdresseConnexion {
  url: string;
  qr: string;
}

export interface InfoConnexion {
  adresses: AdresseConnexion[];
  /** Adresses locales détectées (toujours fournies, pour la connexion automatique). */
  adresses_locales?: string[];
  empreinte: string | null;
  port_http: number;
  port_https: number | null;
  hote: string;
}

export interface RapportImport {
  crees: number;
  modifies: number;
  ignores: number;
  erreurs: string[];
}

export type Reglages = Record<string, string>;

/** Événement temps réel reçu par WebSocket. */
export type Evenement =
  | { type: "bonjour"; data: { utilisateur: string } }
  | { type: "produit"; data: Produit }
  | { type: "produit_supprime"; data: { id: number } }
  | { type: "mouvement"; data: Mouvement }
  | { type: "referentiels" }
  | { type: "reglages" }
  | { type: "utilisateurs" }
  | { type: "recharger" }
  | { type: "clients"; data: { nombre: number } }
  | { type: "alerte_stock"; data: { produit_id: number; nom: string; quantite: number; seuil: number; unite: string; rupture: boolean } }
  | { type: "telephone_connecte"; data: { session: string } }
  | { type: "scan_distant"; data: { session: string; code: string; appliquer: boolean } }
  | { type: "creation_distante"; data: { session: string; code: string; ou: "telephone" | "pc" | null } };
