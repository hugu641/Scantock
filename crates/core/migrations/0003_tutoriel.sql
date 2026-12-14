-- Tutoriel interactif : lancé automatiquement à la première connexion des
-- nouveaux comptes. Les comptes existants sont considérés comme l'ayant vu.
ALTER TABLE utilisateurs ADD COLUMN tutoriel_vu INTEGER NOT NULL DEFAULT 1;
