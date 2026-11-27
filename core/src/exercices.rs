//! Création d'un exercice et matérialisation de ses échéances.
//!
//! Jusqu'ici, seuls la démonstration et les tests savaient créer un exercice.
//! L'anticipation demandée par le client (un versement qui couvre janvier à
//! septembre 2027 alors que 2027 n'existe pas encore) impose de savoir ouvrir
//! l'année suivante : le versement la crée au moment de l'écriture, l'aperçu
//! l'annonce sans écrire.

use chrono::{Datelike, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::erreur::Erreur;

/// Exercice qui serait ouvert si la cascade dépassait le dernier connu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProchainExercice {
    pub libelle: String,
    pub annee: i32,
    pub date_debut: String,
    pub date_fin: String,
    pub montant_mensuel: i64,
}

/// Crée un exercice et ses échéances, mois par mois. Le montant de chaque
/// échéance est figé à sa création (règle de `tarifs::changer`).
pub fn creer(
    con: &Connection,
    libelle: &str,
    debut: NaiveDate,
    fin: NaiveDate,
    montant: i64,
) -> Result<i64, Erreur> {
    if montant <= 0 {
        return Err(Erreur::TarifInvalide);
    }
    if fin < debut {
        return Err(Erreur::ChampIncoherent(
            "la fin de l'exercice précède son début".to_string(),
        ));
    }
    con.execute(
        "INSERT INTO exercices (libelle, date_debut, date_fin, montant_mensuel)
         VALUES (?1, ?2, ?3, ?4)",
        params![libelle, debut.to_string(), fin.to_string(), montant],
    )?;
    let id = con.last_insert_rowid();

    let (mut annee, mut mois) = (debut.year(), debut.month());
    while (annee, mois) <= (fin.year(), fin.month()) {
        let premier = NaiveDate::from_ymd_opt(annee, mois, 1)
            .ok_or(Erreur::DateInvalide(format!("{annee}-{mois:02}-01")))?;
        let date = if premier < debut { debut } else { premier };
        con.execute(
            "INSERT INTO echeances (exercice_id, annee, mois, date_echeance, montant_du)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, annee, mois, date.to_string(), montant],
        )?;
        mois += 1;
        if mois == 13 {
            mois = 1;
            annee += 1;
        }
    }
    Ok(id)
}

/// Exercice qui suivrait le dernier enregistré, **sans rien écrire**.
///
/// Année civile quand le dernier exercice en est une (c'est le cas des
/// données réelles) ; sinon douze mois après sa date de fin. Le tarif reste
/// celui du dernier exercice : une année nouvelle ne change pas la
/// cotisation, seul l'écran Tarif le fait.
pub fn prochain(con: &Connection) -> Result<Option<ProchainExercice>, Erreur> {
    let dernier: Option<(String, String, i64)> = con
        .query_row(
            "SELECT date_debut, date_fin, montant_mensuel
               FROM exercices
              ORDER BY date_debut DESC
              LIMIT 1",
            [],
            |l| Ok((l.get(0)?, l.get(1)?, l.get(2)?)),
        )
        .optional()?;
    let Some((debut, fin, montant)) = dernier else {
        return Ok(None);
    };

    let debut = NaiveDate::parse_from_str(&debut, "%Y-%m-%d")
        .map_err(|_| Erreur::DateInvalide(debut.clone()))?;
    let fin_date =
        NaiveDate::parse_from_str(&fin, "%Y-%m-%d").map_err(|_| Erreur::DateInvalide(fin))?;

    let civile = debut.month() == 1
        && debut.day() == 1
        && fin_date.month() == 12
        && fin_date.day() == 31
        && debut.year() == fin_date.year();

    let (annee, debut, fin, libelle) = if civile {
        let annee = debut.year() + 1;
        let debut = NaiveDate::from_ymd_opt(annee, 1, 1)
            .ok_or(Erreur::DateInvalide(format!("{annee}-01-01")))?;
        let fin = NaiveDate::from_ymd_opt(annee, 12, 31)
            .ok_or(Erreur::DateInvalide(format!("{annee}-12-31")))?;
        (annee, debut, fin, format!("Campagne {annee}"))
    } else {
        let debut = fin_date
            .succ_opt()
            .ok_or(Erreur::DateInvalide(fin_date.to_string()))?;
        // Douze mois pleins après le début, sans déborder sur le mois suivant.
        let fin = debut
            .checked_add_months(chrono::Months::new(12))
            .and_then(|d| d.pred_opt())
            .ok_or(Erreur::DateInvalide(debut.to_string()))?;
        (
            debut.year(),
            debut,
            fin,
            format!("Exercice {} → {}", debut, fin),
        )
    };

    Ok(Some(ProchainExercice {
        libelle,
        annee,
        date_debut: debut.to_string(),
        date_fin: fin.to_string(),
        montant_mensuel: montant,
    }))
}

/// Ouvre l'exercice suivant. Refusé s'il n'existe aucun exercice : sans
/// période de référence, l'application ne devine pas le tarif.
pub fn creer_suivant(con: &Connection) -> Result<ProchainExercice, Erreur> {
    let prochain = prochain(con)?.ok_or_else(|| {
        Erreur::ChampIncoherent(
            "aucun exercice enregistré : créez d'abord le premier exercice".to_string(),
        )
    })?;
    let debut = NaiveDate::parse_from_str(&prochain.date_debut, "%Y-%m-%d")
        .map_err(|_| Erreur::DateInvalide(prochain.date_debut.clone()))?;
    let fin = NaiveDate::parse_from_str(&prochain.date_fin, "%Y-%m-%d")
        .map_err(|_| Erreur::DateInvalide(prochain.date_fin.clone()))?;
    creer(con, &prochain.libelle, debut, fin, prochain.montant_mensuel)?;
    Ok(prochain)
}
