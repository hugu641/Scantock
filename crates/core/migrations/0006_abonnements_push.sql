-- Abonnements aux notifications Web Push (navigateurs / applications installées).
CREATE TABLE abonnements_push (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    utilisateur_id INTEGER NOT NULL REFERENCES utilisateurs(id) ON DELETE CASCADE,
    endpoint       TEXT    NOT NULL UNIQUE,
    p256dh         TEXT    NOT NULL,
    auth           TEXT    NOT NULL,
    cree_le        TEXT    NOT NULL
);

CREATE INDEX idx_abonnements_push_utilisateur ON abonnements_push(utilisateur_id);
