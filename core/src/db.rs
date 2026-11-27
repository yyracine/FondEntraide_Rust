use std::path::Path;

use rusqlite::Connection;

use crate::erreur::Erreur;

/// Version de schéma que ce crate sait lire et écrire.
pub const VERSION_SCHEMA: i64 = 3;

/// Migration v2 → v3, appliquée automatiquement à l'ouverture d'une base v2.
///
/// Trois changements : la table `adhesions` apparaît, `affectations` devient
/// polymorphe (une échéance OU un droit d'adhésion), et les vues sont
/// recréées pour calculer le dû **par membre** (tarif majoré des six premiers
/// mois). SQLite ne sait pas modifier une contrainte : la table est
/// reconstruite, ce qui préserve les identifiants et les montants.
const MIGRATION_V3: &str = r#"
BEGIN;

DROP VIEW IF EXISTS v_echeance_membre;
DROP VIEW IF EXISTS v_solde_membre_exercice;
DROP VIEW IF EXISTS v_encaisse_exercice;
DROP VIEW IF EXISTS v_paiements_incoherents;
DROP VIEW IF EXISTS v_affectations_depassement;

CREATE TABLE adhesions (
    membre_id      INTEGER PRIMARY KEY REFERENCES membres(id) ON DELETE RESTRICT,
    date_adhesion  TEXT NOT NULL,
    droit          INTEGER NOT NULL CHECK (droit > 0),
    mensuel_majore INTEGER NOT NULL CHECK (mensuel_majore > 0),
    mois_majores   INTEGER NOT NULL DEFAULT 6
                   CHECK (mois_majores BETWEEN 0 AND 24),
    cree_le        TEXT NOT NULL DEFAULT (datetime('now')),
    CHECK (date_adhesion IS date(date_adhesion))
);

ALTER TABLE affectations RENAME TO affectations_v2;

CREATE TABLE affectations (
    id          INTEGER PRIMARY KEY,
    paiement_id INTEGER NOT NULL
                REFERENCES paiements(id) ON DELETE CASCADE,
    echeance_id INTEGER
                REFERENCES echeances(id) ON DELETE RESTRICT,
    adhesion_id INTEGER
                REFERENCES adhesions(membre_id) ON DELETE RESTRICT,
    montant     INTEGER NOT NULL CHECK (montant > 0),
    CHECK ((echeance_id IS NULL) <> (adhesion_id IS NULL)),
    UNIQUE (paiement_id, echeance_id),
    UNIQUE (paiement_id, adhesion_id)
);

INSERT INTO affectations (id, paiement_id, echeance_id, adhesion_id, montant)
SELECT id, paiement_id, echeance_id, NULL, montant FROM affectations_v2;

DROP TABLE affectations_v2;

CREATE INDEX idx_affectations_echeance ON affectations(echeance_id);
CREATE INDEX idx_affectations_adhesion ON affectations(adhesion_id);
CREATE INDEX idx_affectations_paiement ON affectations(paiement_id);

CREATE TRIGGER trg_affectation_adhesion_du_membre
BEFORE INSERT ON affectations
WHEN NEW.adhesion_id IS NOT NULL
BEGIN
    SELECT RAISE(ABORT,
        'Le droit d''adhésion réglé n''est pas celui du membre du versement')
    WHERE NEW.adhesion_id IS NOT
          (SELECT membre_id FROM paiements WHERE id = NEW.paiement_id);
END;

CREATE VIEW v_echeance_membre AS
SELECT m.id            AS membre_id,
       TRIM(m.nom || ' ' || IFNULL(m.prenom, '')) AS membre,
       e.id            AS echeance_id,
       e.exercice_id   AS exercice_id,
       e.annee         AS annee,
       e.mois          AS mois,
       e.date_echeance AS date_echeance,
       CASE
         WHEN ad.membre_id IS NOT NULL
          AND e.annee * 100 + e.mois
              >= CAST(strftime('%Y%m', ad.date_adhesion) AS INTEGER)
          AND e.annee * 100 + e.mois
              <  CAST(strftime('%Y%m',
                     date(ad.date_adhesion,
                          '+' || ad.mois_majores || ' months')) AS INTEGER)
         THEN ad.mensuel_majore
         ELSE e.montant_du
       END AS montant_du,
       IFNULL(pay.paye, 0) AS paye,
       MAX(CASE
             WHEN ad.membre_id IS NOT NULL
              AND e.annee * 100 + e.mois
                  >= CAST(strftime('%Y%m', ad.date_adhesion) AS INTEGER)
              AND e.annee * 100 + e.mois
                  <  CAST(strftime('%Y%m',
                         date(ad.date_adhesion,
                              '+' || ad.mois_majores || ' months')) AS INTEGER)
             THEN ad.mensuel_majore
             ELSE e.montant_du
           END - IFNULL(pay.paye, 0), 0) AS reste
  FROM membres m
  JOIN echeances e
    ON (m.date_entree IS NULL
        OR substr(m.date_entree, 1, 7) <= substr(e.date_echeance, 1, 7))
   AND (m.date_sortie IS NULL
        OR substr(m.date_sortie, 1, 7) >= substr(e.date_echeance, 1, 7))
  LEFT JOIN adhesions ad ON ad.membre_id = m.id
  LEFT JOIN (
        SELECT p.membre_id AS membre_id,
               a.echeance_id AS echeance_id,
               SUM(a.montant) AS paye
          FROM affectations a
          JOIN paiements p ON p.id = a.paiement_id
         WHERE a.echeance_id IS NOT NULL
         GROUP BY p.membre_id, a.echeance_id
       ) pay
    ON pay.echeance_id = e.id
   AND pay.membre_id  = m.id
 WHERE m.statut = 'actif';

CREATE VIEW v_solde_membre_exercice AS
SELECT membre_id,
       exercice_id,
       COUNT(*)                                        AS mois_dus,
       SUM(montant_du)                                 AS du,
       SUM(paye)                                       AS paye,
       SUM(reste)                                      AS reste,
       SUM(CASE WHEN reste = 0 THEN 1 ELSE 0 END)      AS mois_a_jour
  FROM v_echeance_membre
 GROUP BY membre_id, exercice_id;

CREATE VIEW v_adhesion_membre AS
SELECT a.membre_id     AS membre_id,
       a.date_adhesion AS date_adhesion,
       a.droit         AS droit,
       (SELECT x.id
          FROM exercices x
         WHERE date(a.date_adhesion)
               BETWEEN date(x.date_debut) AND date(x.date_fin)
         ORDER BY x.date_debut
         LIMIT 1)      AS exercice_id,
       IFNULL(p.paye, 0)                    AS paye,
       MAX(a.droit - IFNULL(p.paye, 0), 0)  AS reste
  FROM adhesions a
  LEFT JOIN (
        SELECT pa.membre_id AS membre_id,
               SUM(af.montant) AS paye
          FROM affectations af
          JOIN paiements pa ON pa.id = af.paiement_id
         WHERE af.adhesion_id IS NOT NULL
         GROUP BY pa.membre_id
       ) p ON p.membre_id = a.membre_id;

CREATE VIEW v_encaisse_exercice AS
SELECT e.exercice_id   AS exercice_id,
       e.annee         AS annee,
       SUM(a.montant)  AS encaisse,
       COUNT(DISTINCT p.id)        AS versements,
       COUNT(DISTINCT p.membre_id) AS cotisants
  FROM affectations a
  JOIN echeances e  ON e.id = a.echeance_id
  JOIN paiements p  ON p.id = a.paiement_id
 GROUP BY e.exercice_id, e.annee;

CREATE VIEW v_encaisse_adhesion AS
SELECT CAST(strftime('%Y', ad.date_adhesion) AS INTEGER) AS annee,
       SUM(a.montant)  AS encaisse,
       COUNT(DISTINCT p.id)        AS versements,
       COUNT(DISTINCT p.membre_id) AS cotisants
  FROM affectations a
  JOIN adhesions ad ON ad.membre_id = a.adhesion_id
  JOIN paiements p  ON p.id = a.paiement_id
 WHERE a.adhesion_id IS NOT NULL
 GROUP BY annee;

CREATE VIEW v_paiements_incoherents AS
SELECT p.id            AS paiement_id,
       p.montant_total AS montant_total,
       IFNULL(SUM(a.montant), 0) AS somme_affectations
  FROM paiements p
  LEFT JOIN affectations a ON a.paiement_id = p.id
 GROUP BY p.id
HAVING p.montant_total <> IFNULL(SUM(a.montant), 0);

CREATE VIEW v_affectations_depassement AS
SELECT p.membre_id    AS membre_id,
       a.echeance_id  AS echeance_id,
       e.annee        AS annee,
       e.mois         AS mois,
       SUM(a.montant) AS total_membre,
       CASE
         WHEN ad.membre_id IS NOT NULL
          AND e.annee * 100 + e.mois
              >= CAST(strftime('%Y%m', ad.date_adhesion) AS INTEGER)
          AND e.annee * 100 + e.mois
              <  CAST(strftime('%Y%m',
                     date(ad.date_adhesion,
                          '+' || ad.mois_majores || ' months')) AS INTEGER)
         THEN ad.mensuel_majore
         ELSE e.montant_du
       END AS montant_du
  FROM affectations a
  JOIN paiements p ON p.id = a.paiement_id
  JOIN echeances e ON e.id = a.echeance_id
  LEFT JOIN adhesions ad ON ad.membre_id = p.membre_id
 WHERE a.echeance_id IS NOT NULL
 GROUP BY p.membre_id, a.echeance_id
HAVING SUM(a.montant) > CASE
         WHEN ad.membre_id IS NOT NULL
          AND e.annee * 100 + e.mois
              >= CAST(strftime('%Y%m', ad.date_adhesion) AS INTEGER)
          AND e.annee * 100 + e.mois
              <  CAST(strftime('%Y%m',
                     date(ad.date_adhesion,
                          '+' || ad.mois_majores || ' months')) AS INTEGER)
         THEN ad.mensuel_majore
         ELSE e.montant_du
       END
UNION ALL
SELECT p.membre_id,
       NULL AS echeance_id,
       CAST(strftime('%Y', ad.date_adhesion) AS INTEGER) AS annee,
       0    AS mois,
       SUM(a.montant) AS total_membre,
       ad.droit       AS montant_du
  FROM affectations a
  JOIN paiements p   ON p.id = a.paiement_id
  JOIN adhesions ad  ON ad.membre_id = a.adhesion_id
 WHERE a.adhesion_id IS NOT NULL
 GROUP BY p.membre_id
HAVING SUM(a.montant) > ad.droit;

PRAGMA user_version = 3;
COMMIT;
"#;

/// Ouvre la base, applique les PRAGMA et refuse un schéma inconnu.
///
/// `journal_mode = WAL` : les lectures ne bloquent pas l'écriture d'un reçu.
pub fn ouvrir(chemin: &Path) -> Result<Connection, Erreur> {
    let con = Connection::open(chemin)?;
    preparer(&con)?;
    Ok(con)
}

/// Prépare une connexion : PRAGMA, migration v2 → v3 si nécessaire, puis
/// contrôle de la version. Sans ce contrôle, une base d'une autre génération
/// s'ouvrirait et les requêtes échoueraient au premier écran.
pub fn preparer(con: &Connection) -> Result<(), Erreur> {
    con.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;",
    )?;

    let mut version: i64 = con.query_row("PRAGMA user_version", [], |l| l.get(0))?;
    if version == 2 {
        con.execute_batch(MIGRATION_V3)?;
        version = con.query_row("PRAGMA user_version", [], |l| l.get(0))?;
    }
    if version != VERSION_SCHEMA {
        return Err(Erreur::SchemaIncompatible {
            trouve: version,
            attendu: VERSION_SCHEMA,
        });
    }
    Ok(())
}

/// Vérifications à faire au démarrage : intégrité, clés étrangères, et
/// l'invariant « montant total = somme des affectations ».
pub fn autodiagnostic(con: &Connection) -> Result<Vec<String>, Erreur> {
    let mut alertes = Vec::new();

    let integrite: String = con.query_row("PRAGMA integrity_check", [], |l| l.get(0))?;
    if integrite != "ok" {
        alertes.push(format!("intégrité de la base : {integrite}"));
    }

    let mut stmt = con.prepare("PRAGMA foreign_key_check")?;
    let orphelines = stmt.query_map([], |_| Ok(()))?.count();
    if orphelines > 0 {
        alertes.push(format!("{orphelines} clé(s) étrangère(s) orpheline(s)"));
    }
    drop(stmt);

    let incoherents: i64 =
        con.query_row("SELECT COUNT(*) FROM v_paiements_incoherents", [], |l| {
            l.get(0)
        })?;
    if incoherents > 0 {
        alertes.push(format!("{incoherents} paiement(s) incohérent(s)"));
    }

    let depassements: i64 =
        con.query_row("SELECT COUNT(*) FROM v_affectations_depassement", [], |l| {
            l.get(0)
        })?;
    if depassements > 0 {
        alertes.push(format!(
            "{depassements} mois réglé(s) au-delà du dû (historique importé)"
        ));
    }

    Ok(alertes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_base_v2_est_migree_en_v3_sans_perdre_les_montants() {
        let con = Connection::open_in_memory().expect("base mémoire");
        con.execute_batch(
            "CREATE TABLE membres (id INTEGER PRIMARY KEY);
             CREATE TABLE exercices (
                 id INTEGER PRIMARY KEY, date_debut TEXT, date_fin TEXT);
             CREATE TABLE echeances (
                 id INTEGER PRIMARY KEY, exercice_id INTEGER, annee INTEGER,
                 mois INTEGER, date_echeance TEXT, montant_du INTEGER);
             CREATE TABLE paiements (
                 id INTEGER PRIMARY KEY, membre_id INTEGER, montant_total INTEGER);
             CREATE TABLE affectations (
                 id INTEGER PRIMARY KEY, paiement_id INTEGER NOT NULL,
                 echeance_id INTEGER NOT NULL, montant INTEGER NOT NULL,
                 UNIQUE (paiement_id, echeance_id));
             INSERT INTO membres VALUES (1);
             INSERT INTO exercices VALUES (1, '2026-01-01', '2026-12-31');
             INSERT INTO echeances VALUES (1, 1, 2026, 1, '2026-01-01', 1_000);
             INSERT INTO paiements VALUES (1, 1, 1_000);
             INSERT INTO affectations VALUES (1, 1, 1, 1_000);
             PRAGMA user_version = 2;",
        )
        .expect("schéma v2 minimal");

        preparer(&con).expect("migration");

        let version: i64 = con
            .query_row("PRAGMA user_version", [], |l| l.get(0))
            .unwrap();
        assert_eq!(version, VERSION_SCHEMA);
        let total: i64 = con
            .query_row("SELECT SUM(montant) FROM affectations", [], |l| l.get(0))
            .unwrap();
        assert_eq!(total, 1_000, "les affectations v2 sont conservées");
        let adhesions: i64 = con
            .query_row("SELECT COUNT(*) FROM adhesions", [], |l| l.get(0))
            .unwrap();
        assert_eq!(adhesions, 0, "aucun rattrapage pour l'historique");
    }
}
