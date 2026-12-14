-- Suggestions envoyées depuis l'application : idées d'ajouts, améliorations, problèmes.
CREATE TABLE suggestions (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    genre       TEXT NOT NULL DEFAULT 'idee',      -- idee | amelioration | probleme
    titre       TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    auteur_id   INTEGER REFERENCES utilisateurs(id) ON DELETE SET NULL,
    auteur      TEXT NOT NULL DEFAULT '',          -- nom gardé si le compte est supprimé
    statut      TEXT NOT NULL DEFAULT 'nouvelle',  -- nouvelle | envoyee | faite | refusee
    cree_le     TEXT NOT NULL
);
CREATE INDEX suggestions_statut ON suggestions(statut);
