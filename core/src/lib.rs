//! Cœur métier du Fonds d'Entraide.
//!
//! Ce crate ne connaît ni Tauri ni l'interface : il ne manipule que des types
//! du domaine et une base SQLite au schéma v3 (`schema_v3.sql`). C'est ce qui
//! permet de tester l'argent (`cargo test`) sans lancer de fenêtre.
//!
//! Règles appliquées ici, conformes aux décisions D1–D3 du plan :
//! - une échéance est un mois civil d'un exercice (D1) ;
//! - les montants sont des entiers de FCFA (D2) ;
//! - un versement se ventile en cascade : le droit d'adhésion d'abord, puis
//!   les mois impayés du plus ancien au plus récent, **y compris à venir**
//!   (anticipation, limitée à l'ouverture d'un seul exercice) ; ce qui dépasse
//!   le dû connu est refusé ;
//! - un nouveau membre paie 2 000 F de droit d'adhésion et 2 000 F par mois
//!   pendant ses six premiers mois, puis le tarif de droit commun.

#![forbid(unsafe_code)]

pub mod adhesions;
pub mod db;
pub mod demo;
pub mod domaine;
pub mod erreur;
pub mod exercices;
pub mod exports;
pub mod hierarchie;
pub mod membres;
pub mod noeuds;
pub mod purge;
pub mod recus;
pub mod sauvegardes;
pub mod tarifs;
pub mod ventilation;

// Réexporté pour que la coquille Tauri n'ait pas à dépendre de rusqlite
// dans une version potentiellement différente.
pub use rusqlite;

pub use domaine::{EcheanceImpayee, Paiement, Solde, Ventilation};
pub use erreur::Erreur;
