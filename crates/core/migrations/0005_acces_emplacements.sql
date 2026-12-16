-- Accès limité par emplacement : un utilisateur « restreint » ne voit que les
-- articles rangés dans les emplacements autorisés (l'administrateur voit tout).
ALTER TABLE utilisateurs ADD COLUMN restreint INTEGER NOT NULL DEFAULT 0;

CREATE TABLE utilisateur_emplacements (
    utilisateur_id INTEGER NOT NULL REFERENCES utilisateurs(id) ON DELETE CASCADE,
    emplacement_id INTEGER NOT NULL REFERENCES emplacements(id) ON DELETE CASCADE,
    PRIMARY KEY (utilisateur_id, emplacement_id)
);
