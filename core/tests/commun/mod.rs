//! Copie de travail commune aux suites d'intégration.
//!
//! `acceptation`, `hierarchie` et `purge` tournent sur `core/tests/base_test.db`,
//! la copie **anonymisée** de l'historique versionnée avec le code : la CI les
//! exécute sans jamais disposer des données nominatives des 599 membres.
//!
//! La copie garde les chiffres de l'original — identifiants, liens de parenté,
//! exercices, échéances, montants, 7 clans, 391 familles, 599 membres,
//! 227 versements, 1 807 000 F — tandis que `scripts/base_test.py` remplace le
//! nominatif puis brouille les quasi-identifiants : sexes et ordres de fratrie
//! redistribués, dates d'entrée, de sortie et de statut décalées par membre,
//! versements réattribués avec une date décalée et des reçus redistribués. Il
//! vérifie ensuite que les chiffres n'ont pas bougé et qu'aucune valeur ne
//! reste sur son porteur d'origine. Les tests figent donc les chiffres du
//! Fonds, jamais ses personnes.
//!
//! `FONDS_BASE` fait tourner les mêmes suites sur une autre base, par exemple
//! la vraie : `FONDS_BASE=cotisations_v2.db cargo test -p fonds-core`.

use std::path::PathBuf;

/// Base de test versionnée, rangée à côté des suites.
const BASE_TEST: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/base_test.db");

/// Copie la base de test dans un dossier temporaire — les suites écrivent,
/// la copie versionnée reste intacte — et renvoie ce dossier, à garder ouvert
/// jusqu'à la fin du test, avec le chemin de la copie.
pub fn copie() -> (tempfile::TempDir, PathBuf) {
    let source = match std::env::var_os("FONDS_BASE") {
        Some(chemin) => PathBuf::from(chemin),
        None => PathBuf::from(BASE_TEST),
    };
    let dir = tempfile::tempdir().expect("dossier temporaire");
    let chemin = dir.path().join("cotisations.db");
    std::fs::copy(&source, &chemin).unwrap_or_else(|e| {
        panic!(
            "copie de {} impossible ({e}) : lancer `python scripts/base_test.py`, \
             ou donner FONDS_BASE=/chemin/vers/cotisations_v2.db",
            source.display()
        )
    });
    (dir, chemin)
}
