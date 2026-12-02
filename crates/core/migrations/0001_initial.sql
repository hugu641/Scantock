-- Schéma initial de Scantock.
-- Toutes les dates sont stockées en texte ISO 8601 (UTC).

CREATE TABLE categories (
    id      INTEGER PRIMARY KEY AUTOINCREMENT,
    nom     TEXT    NOT NULL UNIQUE COLLATE NOCASE,
    couleur TEXT    NOT NULL DEFAULT '#64748b'
);

CREATE TABLE emplacements (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    nom         TEXT    NOT NULL UNIQUE COLLATE NOCASE,
    description TEXT    NOT NULL DEFAULT ''
);

CREATE TABLE produits (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    -- Code principal (dupliqué dans codes_produit pour la recherche).
    code           TEXT    NOT NULL UNIQUE,
    nom            TEXT    NOT NULL,
    description    TEXT    NOT NULL DEFAULT '',
    categorie_id   INTEGER REFERENCES categories(id) ON DELETE SET NULL,
    emplacement_id INTEGER REFERENCES emplacements(id) ON DELETE SET NULL,
    unite          TEXT    NOT NULL DEFAULT 'pièce',
    quantite       REAL    NOT NULL DEFAULT 0 CHECK (quantite >= 0),
    seuil_min      REAL    NOT NULL DEFAULT 0,
    prix_achat     REAL,
    photo          TEXT,
    cree_le        TEXT    NOT NULL,
    modifie_le     TEXT    NOT NULL
);

CREATE INDEX idx_produits_nom ON produits(nom);
CREATE INDEX idx_produits_categorie ON produits(categorie_id);
CREATE INDEX idx_produits_emplacement ON produits(emplacement_id);

-- Tous les codes d'un produit (code principal, EAN fabricant, étiquette interne...).
CREATE TABLE codes_produit (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    produit_id INTEGER NOT NULL REFERENCES produits(id) ON DELETE CASCADE,
    code       TEXT    NOT NULL UNIQUE
);

CREATE INDEX idx_codes_produit ON codes_produit(produit_id);

-- Champs personnalisés clé / valeur.
CREATE TABLE champs_produit (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    produit_id INTEGER NOT NULL REFERENCES produits(id) ON DELETE CASCADE,
    cle        TEXT    NOT NULL,
    valeur     TEXT    NOT NULL DEFAULT '',
    UNIQUE (produit_id, cle)
);

CREATE TABLE utilisateurs (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    nom      TEXT    NOT NULL UNIQUE COLLATE NOCASE,
    pin_hash TEXT    NOT NULL,
    role     TEXT    NOT NULL CHECK (role IN ('admin', 'utilisateur', 'lecture')),
    cree_le  TEXT    NOT NULL
);

CREATE TABLE mouvements (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    -- Le produit peut être supprimé : on garde l'historique avec son nom.
    produit_id          INTEGER REFERENCES produits(id) ON DELETE SET NULL,
    produit_nom         TEXT    NOT NULL,
    produit_code        TEXT    NOT NULL,
    type                TEXT    NOT NULL CHECK (type IN ('entree', 'sortie', 'inventaire', 'transfert')),
    quantite            REAL    NOT NULL,
    stock_avant         REAL    NOT NULL,
    stock_apres         REAL    NOT NULL,
    emplacement_source  TEXT,
    emplacement_dest    TEXT,
    utilisateur_id      INTEGER REFERENCES utilisateurs(id) ON DELETE SET NULL,
    utilisateur_nom     TEXT    NOT NULL DEFAULT '',
    note                TEXT    NOT NULL DEFAULT '',
    date                TEXT    NOT NULL
);

CREATE INDEX idx_mouvements_date ON mouvements(date DESC);
CREATE INDEX idx_mouvements_produit ON mouvements(produit_id);

-- Sessions : on ne stocke que l'empreinte SHA-256 du jeton.
CREATE TABLE sessions (
    jeton_hash     TEXT    PRIMARY KEY,
    utilisateur_id INTEGER NOT NULL REFERENCES utilisateurs(id) ON DELETE CASCADE,
    cree_le        TEXT    NOT NULL,
    expire_le      TEXT    NOT NULL
);

-- Réglages génériques clé / valeur (nom de l'entreprise, unités, compteur d'étiquettes...).
CREATE TABLE reglages (
    cle    TEXT PRIMARY KEY,
    valeur TEXT NOT NULL
);

INSERT INTO reglages (cle, valeur) VALUES
    ('nom_entreprise', 'Mon entreprise'),
    ('unites', '["pièce","m","kg","L","g","cm","m²","boîte","lot"]'),
    ('prochain_code_interne', '1'),
    ('prefixe_code_interne', 'STK-');
