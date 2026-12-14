-- Postes de scan : liens permanents (QR imprimé) qui permettent à n'importe quel
-- téléphone de scanner et d'ajouter / retirer du stock sans PC ni connexion.
CREATE TABLE postes_scan (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    nom            TEXT    NOT NULL,
    jeton          TEXT    NOT NULL UNIQUE,
    utilisateur_id INTEGER NOT NULL REFERENCES utilisateurs(id) ON DELETE CASCADE,
    cree_le        TEXT    NOT NULL
);
