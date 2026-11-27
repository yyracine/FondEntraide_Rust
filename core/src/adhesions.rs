//! Droit d'adhésion et tarif majoré d'un nouveau membre.
//!
//! Règle demandée par le client : tout nouveau membre paie 2 000 F de droit
//! d'adhésion, puis 2 000 F par mois pendant ses **six premiers mois** et
//! 1 000 F ensuite, comme tout le monde. Les deux montants sont figés dans la
//! table `adhesions` : un changement de tarif général ne réécrit pas ce qu'un
//! membre doit déjà.

use chrono::{Datelike, Months, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::erreur::Erreur;

/// Droit d'adhésion demandé à tout nouveau membre.
pub const DROIT_ADHESION: i64 = 2_000;
/// Cotisation mensuelle des six premiers mois.
pub const MENSUEL_MAJORE: i64 = 2_000;
/// Nombre de mois facturés au tarif majoré, à partir du mois d'adhésion.
pub const MOIS_MAJORES: i64 = 6;

/// Ce que la fiche affiche du droit d'adhésion : montant, déjà réglé, reste.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Adhesion {
    pub membre_id: i64,
    pub date_adhesion: String,
    pub droit: i64,
    pub mois_majores: i64,
    pub paye: i64,
    pub reste: i64,
    /// Exercice qui contient la date d'adhésion, s'il existe.
    pub exercice_id: Option<i64>,
}

fn cle(annee: i32, mois: u32) -> i32 {
    annee * 100 + mois as i32
}

/// Clé `AAAAMM` du mois qui suit de `mois` mois celui de `date`.
fn cle_decalee(date: &str, mois: u32) -> Result<i32, Erreur> {
    let jour = NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .map_err(|_| Erreur::DateMalFormee(date.to_string()))?;
    let decale = jour
        .checked_add_months(Months::new(mois))
        .ok_or_else(|| Erreur::DateInvalide(date.to_string()))?;
    Ok(cle(decale.year(), decale.month()))
}

/// Enregistre l'adhésion d'un membre. Appelée dans la transaction qui crée le
/// membre : aucune fiche ne peut exister sans son droit.
pub fn creer(con: &Connection, membre_id: i64, date_adhesion: &str) -> Result<(), Erreur> {
    NaiveDate::parse_from_str(date_adhesion, "%Y-%m-%d")
        .map_err(|_| Erreur::DateMalFormee(date_adhesion.to_string()))?;
    con.execute(
        "INSERT INTO adhesions (membre_id, date_adhesion, droit, mensuel_majore, mois_majores)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(membre_id) DO NOTHING",
        params![
            membre_id,
            date_adhesion,
            DROIT_ADHESION,
            MENSUEL_MAJORE,
            MOIS_MAJORES
        ],
    )?;
    Ok(())
}

/// Déplace la date d'adhésion tant que le droit n'a rien reçu : une faute de
/// frappe sur l'inscription doit pouvoir se corriger. Dès le premier franc
/// encaissé, la date est figée (le reçu remis mentionne la période).
pub fn corriger_date(con: &Connection, membre_id: i64, date_adhesion: &str) -> Result<(), Erreur> {
    NaiveDate::parse_from_str(date_adhesion, "%Y-%m-%d")
        .map_err(|_| Erreur::DateMalFormee(date_adhesion.to_string()))?;
    let adhesion = lire(con, membre_id)?;
    let Some(adhesion) = adhesion else {
        return Ok(());
    };
    if adhesion.date_adhesion == date_adhesion {
        return Ok(());
    }
    if adhesion.paye > 0 {
        return Err(Erreur::ChampIncoherent(
            "la date d'adhésion est figée : le droit d'adhésion a déjà reçu un versement"
                .to_string(),
        ));
    }
    con.execute(
        "UPDATE adhesions SET date_adhesion = ?2 WHERE membre_id = ?1",
        params![membre_id, date_adhesion],
    )?;
    Ok(())
}

/// Adhésion d'un membre, ou `None` pour un membre repris de l'historique
/// (aucun rattrapage n'a été demandé).
pub fn lire(con: &Connection, membre_id: i64) -> Result<Option<Adhesion>, Erreur> {
    con.query_row(
        "SELECT va.membre_id, va.date_adhesion, va.droit, a.mois_majores,
                va.paye, va.reste, va.exercice_id
           FROM v_adhesion_membre va
           JOIN adhesions a ON a.membre_id = va.membre_id
          WHERE va.membre_id = ?1",
        params![membre_id],
        |l| {
            Ok(Adhesion {
                membre_id: l.get(0)?,
                date_adhesion: l.get(1)?,
                droit: l.get(2)?,
                mois_majores: l.get(3)?,
                paye: l.get(4)?,
                reste: l.get(5)?,
                exercice_id: l.get(6)?,
            })
        },
    )
    .optional()
    .map_err(Erreur::from)
}

/// Vrai si le mois demandé tombe dans les six mois au tarif majoré.
pub fn mois_majore(
    con: &Connection,
    membre_id: i64,
    annee: i32,
    mois: u32,
) -> Result<bool, Erreur> {
    let adhesion = lire(con, membre_id)?;
    let Some(adhesion) = adhesion else {
        return Ok(false);
    };
    let debut = cle_decalee(&adhesion.date_adhesion, 0)?;
    let fin = cle_decalee(&adhesion.date_adhesion, adhesion.mois_majores as u32)?;
    let mois_demande = cle(annee, mois);
    Ok(mois_demande >= debut && mois_demande < fin)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_mois_majores_a_partir_du_mois_d_adhesion() {
        assert_eq!(cle_decalee("2026-08-10", 0).unwrap(), 202608);
        assert_eq!(cle_decalee("2026-08-10", 6).unwrap(), 202702);
        assert_eq!(cle_decalee("2026-01-01", 6).unwrap(), 202607);
        assert_eq!(cle_decalee("2026-12-15", 6).unwrap(), 202706);
    }

    #[test]
    fn le_mois_d_entree_est_majore_meme_s_il_est_commence() {
        let mois = cle(2026, 8);
        assert!(mois >= cle_decalee("2026-08-10", 0).unwrap());
        assert!(mois < cle_decalee("2026-08-10", 6).unwrap());
    }
}
