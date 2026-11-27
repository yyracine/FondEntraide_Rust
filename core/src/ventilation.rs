use chrono::{Datelike, Months, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension};

use crate::adhesions;
use crate::domaine::{
    EcheanceImpayee, MoisMembre, Paiement, PaiementHistorique, PlanVentilation, Solde, Ventilation,
};
use crate::erreur::Erreur;
use crate::exercices;
use crate::recus;

/// Montant dû par **ce** membre pour une échéance donnée : tarif majoré
/// pendant les six mois qui suivent l'adhésion, tarif de l'échéance ensuite.
/// Les alias `ad`, `e` et `m` doivent exister dans la requête.
const DU_MEMBRE: &str = "CASE
         WHEN ad.membre_id IS NOT NULL
          AND e.annee * 100 + e.mois
              >= CAST(strftime('%Y%m', ad.date_adhesion) AS INTEGER)
          AND e.annee * 100 + e.mois
              <  CAST(strftime('%Y%m',
                     date(ad.date_adhesion,
                          '+' || ad.mois_majores || ' months')) AS INTEGER)
         THEN ad.mensuel_majore
         ELSE e.montant_du
       END";

/// Nombre maximal d'exercices ouverts par un seul versement : un versement
/// peut anticiper l'année suivante, pas dix ans.
const ANTICIPATION_MAX: usize = 1;

/// Un dû encore ouvert : le droit d'adhésion ou un mois d'exercice. `adhesion`
/// est explicite, car un mois d'exercice pas encore créé n'a pas non plus
/// d'échéance : l'absence d'`echeance_id` ne suffit pas à reconnaître le droit.
struct Due {
    echeance_id: Option<i64>,
    annee: i32,
    mois: u32,
    date: NaiveDate,
    reste: i64,
    adhesion: bool,
}

fn allouer(dues: &[Due], reste: &mut i64, affectations: &mut Vec<Ventilation>) {
    for due in dues {
        if *reste == 0 {
            break;
        }
        let part = due.reste.min(*reste);
        if part > 0 {
            affectations.push(Ventilation {
                echeance_id: due.echeance_id.unwrap_or(0),
                annee: due.annee,
                mois: due.mois,
                montant: part,
                adhesion: due.adhesion,
            });
            *reste -= part;
        }
    }
}

/// Dûs ouverts d'un membre : le droit d'adhésion d'abord (créance unique),
/// puis les mois impayés depuis l'exercice choisi, **échus ou non**.
fn dues_impayees(con: &Connection, membre_id: i64, exercice_id: i64) -> Result<Vec<Due>, Erreur> {
    let mut dues: Vec<Due> = Vec::new();

    let adhesion: Option<(String, i64)> = con
        .query_row(
            "SELECT date_adhesion, reste
               FROM v_adhesion_membre
              WHERE membre_id = ?1 AND reste > 0",
            params![membre_id],
            |l| Ok((l.get(0)?, l.get(1)?)),
        )
        .ok();
    if let Some((date, reste)) = adhesion {
        let jour = NaiveDate::parse_from_str(&date, "%Y-%m-%d")
            .map_err(|_| Erreur::DateInvalide(date.clone()))?;
        dues.push(Due {
            echeance_id: None,
            annee: jour.year(),
            mois: 0,
            date: jour,
            reste,
            adhesion: true,
        });
    }

    let sql = format!(
        "SELECT e.id, e.annee, e.mois, e.date_echeance,
                ({DU_MEMBRE}) - IFNULL(pay.paye, 0) AS reste
           FROM echeances e
           JOIN exercices ex ON ex.id = e.exercice_id
           JOIN membres m
             ON m.id = ?1
            AND m.statut = 'actif'
            AND (m.date_entree IS NULL
                 OR substr(m.date_entree, 1, 7) <= substr(e.date_echeance, 1, 7))
            AND (m.date_sortie IS NULL
                 OR substr(m.date_sortie, 1, 7) >= substr(e.date_echeance, 1, 7))
           LEFT JOIN adhesions ad ON ad.membre_id = m.id
           LEFT JOIN (SELECT a.echeance_id AS echeance_id,
                             SUM(a.montant)  AS paye
                        FROM affectations a
                        JOIN paiements p ON p.id = a.paiement_id
                       WHERE p.membre_id = ?1 AND a.echeance_id IS NOT NULL
                       GROUP BY a.echeance_id) pay
             ON pay.echeance_id = e.id
          WHERE ex.date_debut
                >= IFNULL((SELECT date_debut FROM exercices WHERE id = ?2),
                          '0000-00-00')
          ORDER BY e.annee, e.mois"
    );
    let mut stmt = con.prepare(&sql)?;
    let lignes = stmt.query_map(params![membre_id, exercice_id], |l| {
        Ok((
            l.get::<_, i64>(0)?,
            l.get::<_, i32>(1)?,
            l.get::<_, u32>(2)?,
            l.get::<_, String>(3)?,
            l.get::<_, i64>(4)?,
        ))
    })?;
    for ligne in lignes {
        let (echeance_id, annee, mois, date, reste) = ligne?;
        if reste <= 0 {
            continue;
        }
        let jour = NaiveDate::parse_from_str(&date, "%Y-%m-%d")
            .map_err(|_| Erreur::DateInvalide(date.clone()))?;
        dues.push(Due {
            echeance_id: Some(echeance_id),
            annee,
            mois,
            date: jour,
            reste,
            adhesion: false,
        });
    }
    Ok(dues)
}

/// Échéances **échues** et encore impayées d'un membre sur un exercice, de la
/// plus ancienne à la plus récente. Conserve la lecture stricte d'un exercice
/// (elle sert aux écrans qui ne veulent pas des mois à venir).
pub fn echeances_impayees(
    con: &Connection,
    membre_id: i64,
    exercice_id: i64,
    date_paiement: NaiveDate,
) -> Result<Vec<EcheanceImpayee>, Erreur> {
    Ok(dues_impayees(con, membre_id, exercice_id)?
        .into_iter()
        .filter_map(|due| {
            let echeance_id = due.echeance_id?;
            (due.date <= date_paiement).then_some(EcheanceImpayee {
                echeance_id,
                annee: due.annee,
                mois: due.mois,
                date_echeance: due.date,
                reste: due.reste,
            })
        })
        .collect())
}

/// Solde d'un membre sur un exercice, ou `None` s'il n'y est pas assujetti
/// (statut non actif, ou bornes d'entrée/sortie hors période).
pub fn solde(con: &Connection, membre_id: i64, exercice_id: i64) -> Result<Option<Solde>, Erreur> {
    let mut stmt = con.prepare(
        "SELECT mois_dus, du, paye, reste, mois_a_jour
           FROM v_solde_membre_exercice
          WHERE membre_id = ?1 AND exercice_id = ?2",
    )?;
    let mut lignes = stmt.query(params![membre_id, exercice_id])?;
    match lignes.next()? {
        Some(l) => Ok(Some(Solde {
            exercice_id,
            mois_dus: l.get(0)?,
            du: l.get(1)?,
            paye: l.get(2)?,
            reste: l.get(3)?,
            mois_a_jour: l.get(4)?,
        })),
        None => Ok(None),
    }
}

/// Variante de [`ventiler`] qui reçoit la date en ISO (`AAAA-MM-JJ`), pour
/// que la coquille Tauri n'ait pas à manipuler `chrono`.
pub fn ventiler_iso(
    con: &mut Connection,
    membre_id: i64,
    exercice_id: i64,
    total: i64,
    date_paiement: &str,
    mode: &str,
) -> Result<Paiement, Erreur> {
    let date = NaiveDate::parse_from_str(date_paiement, "%Y-%m-%d")
        .map_err(|_| Erreur::DateInvalide(date_paiement.to_string()))?;
    ventiler(con, membre_id, exercice_id, total, date, mode)
}

/// Clé `AAAAMM` des sept premiers caractères d'une date ISO : un mois se
/// compare en entier, sans regarder le jour (le 15 mars, c'est mars).
fn cle_mois(date: &str) -> Result<i32, Erreur> {
    let mut morceaux = date.split('-');
    let annee: i32 = morceaux
        .next()
        .and_then(|annee| annee.parse().ok())
        .ok_or_else(|| Erreur::DateInvalide(date.to_string()))?;
    let mois: i32 = morceaux
        .next()
        .and_then(|mois| mois.parse().ok())
        .ok_or_else(|| Erreur::DateInvalide(date.to_string()))?;
    Ok(annee * 100 + mois)
}

/// Mois d'un exercice qui n'existe pas encore, avec le tarif **du membre** :
/// un membre encore dans ses six mois majorés paie 2 000 F en janvier 2027
/// même si l'exercice est créé au tarif de 1 000 F.
///
/// Les bornes du membre s'appliquent comme dans `dues_impayees` : une personne
/// sortie en juin, pas encore entrée ou inactive n'a rien à payer sur une année
/// qui n'existe pas encore. Sans ce filtre, une anticipation ouvrait l'exercice
/// suivant pour quelqu'un qui n'y cotise pas, et l'écriture des affectations
/// butait ensuite sur la clé étrangère.
fn mois_futurs(
    con: &Connection,
    membre_id: i64,
    prochain: &exercices::ProchainExercice,
) -> Result<Vec<Due>, Erreur> {
    let debut = NaiveDate::parse_from_str(&prochain.date_debut, "%Y-%m-%d")
        .map_err(|_| Erreur::DateInvalide(prochain.date_debut.clone()))?;
    let fin = NaiveDate::parse_from_str(&prochain.date_fin, "%Y-%m-%d")
        .map_err(|_| Erreur::DateInvalide(prochain.date_fin.clone()))?;

    let bornes: Option<(String, Option<String>, Option<String>)> = con
        .query_row(
            "SELECT statut, date_entree, date_sortie FROM membres WHERE id = ?1",
            params![membre_id],
            |l| Ok((l.get(0)?, l.get(1)?, l.get(2)?)),
        )
        .optional()?;
    let Some((statut, entree, sortie)) = bornes else {
        return Ok(Vec::new());
    };
    if statut != "actif" {
        return Ok(Vec::new());
    }
    let depuis = entree.as_deref().map(cle_mois).transpose()?;
    let jusqu = sortie.as_deref().map(cle_mois).transpose()?;

    let mut dues = Vec::new();
    let mut curseur = NaiveDate::from_ymd_opt(debut.year(), debut.month(), 1)
        .ok_or_else(|| Erreur::DateInvalide(prochain.date_debut.clone()))?;
    while curseur <= fin {
        let cle = curseur.year() * 100 + curseur.month() as i32;
        if depuis.is_none_or(|depuis| cle >= depuis) && jusqu.is_none_or(|jusqu| cle <= jusqu) {
            let majore = adhesions::mois_majore(con, membre_id, curseur.year(), curseur.month())?;
            let date = if curseur < debut { debut } else { curseur };
            dues.push(Due {
                echeance_id: None,
                annee: curseur.year(),
                mois: curseur.month(),
                date,
                adhesion: false,
                reste: if majore {
                    adhesions::MENSUEL_MAJORE
                } else {
                    prochain.montant_mensuel
                },
            });
        }
        curseur = curseur
            .checked_add_months(Months::new(1))
            .ok_or_else(|| Erreur::DateInvalide(prochain.date_fin.clone()))?;
    }
    Ok(dues)
}

/// Cascade : chaque franc va au droit d'adhésion s'il reste dû, puis au mois
/// impayé le plus ancien, **y compris à venir**. Le versement peut donc régler
/// septembre 2027 alors qu'on est en décembre 2026 : c'est l'anticipation
/// demandée par le client.
///
/// Ne touche à rien : `annees_a_creer` annonce les exercices qui manquent.
pub fn plan_ventilation(
    con: &Connection,
    membre_id: i64,
    exercice_id: i64,
    total: i64,
    _date_paiement: NaiveDate,
) -> Result<PlanVentilation, Erreur> {
    if total <= 0 {
        return Err(Erreur::MontantInvalide(total));
    }

    let dues = dues_impayees(con, membre_id, exercice_id)?;
    let mut reste = total;
    let mut affectations: Vec<Ventilation> = Vec::new();
    allouer(&dues, &mut reste, &mut affectations);

    let mut annees_a_creer: Vec<i32> = Vec::new();
    while reste > 0 && annees_a_creer.len() < ANTICIPATION_MAX {
        let Some(prochain) = exercices::prochain(con)? else {
            break;
        };
        let futures = mois_futurs(con, membre_id, &prochain)?;
        if futures.is_empty() {
            break;
        }
        let avant = affectations.len();
        allouer(&futures, &mut reste, &mut affectations);
        if affectations.len() == avant {
            break;
        }
        annees_a_creer.push(prochain.annee);
    }

    if affectations.is_empty() {
        return Err(Erreur::AucuneEcheance);
    }

    Ok(PlanVentilation {
        ventile: total - reste,
        reliquat: reste,
        affectations,
        annees_a_creer,
    })
}

/// Variante de [`plan_ventilation`] qui reçoit la date en ISO (`AAAA-MM-JJ`).
pub fn plan_ventilation_iso(
    con: &Connection,
    membre_id: i64,
    exercice_id: i64,
    total: i64,
    date_paiement: &str,
) -> Result<PlanVentilation, Erreur> {
    let date = NaiveDate::parse_from_str(date_paiement, "%Y-%m-%d")
        .map_err(|_| Erreur::DateInvalide(date_paiement.to_string()))?;
    plan_ventilation(con, membre_id, exercice_id, total, date)
}

/// Enregistre un versement : ventilation en cascade, écriture du paiement,
/// numéro de reçu et contrôle d'incohérence, **dans une seule transaction**.
///
/// Si le versement anticipe au-delà du dernier exercice, l'exercice suivant
/// est créé dans la même transaction, puis la ventilation est recalculée sur
/// les échéances réelles.
///
/// Refus possibles (aucune écriture) :
/// - `Reliquat` : le montant dépasse le dû connu, même avec un exercice d'avance ;
/// - `AucuneEcheance` : tout est déjà réglé et rien ne peut être anticipé.
pub fn ventiler(
    con: &mut Connection,
    membre_id: i64,
    exercice_id: i64,
    total: i64,
    date_paiement: NaiveDate,
    mode: &str,
) -> Result<Paiement, Erreur> {
    if total <= 0 {
        return Err(Erreur::MontantInvalide(total));
    }

    let tx = con.transaction()?;

    let membre_existe: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM membres WHERE id = ?1)",
        params![membre_id],
        |l| l.get(0),
    )?;
    if !membre_existe {
        return Err(Erreur::MembreInconnu(membre_id));
    }

    let exercice_existe: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM exercices WHERE id = ?1)",
        params![exercice_id],
        |l| l.get(0),
    )?;
    if !exercice_existe {
        return Err(Erreur::ExerciceInconnu(exercice_id));
    }

    let mut plan = plan_ventilation(&tx, membre_id, exercice_id, total, date_paiement)?;
    if plan.reliquat > 0 {
        return Err(Erreur::Reliquat(total, plan.reliquat));
    }

    if !plan.annees_a_creer.is_empty() {
        for _ in &plan.annees_a_creer {
            exercices::creer_suivant(&tx)?;
        }
        plan = plan_ventilation(&tx, membre_id, exercice_id, total, date_paiement)?;
        if plan.reliquat > 0 {
            return Err(Erreur::Reliquat(total, plan.reliquat));
        }
    }

    tx.execute(
        "INSERT INTO paiements (membre_id, date_paiement, montant_total, mode)
         VALUES (?1, ?2, ?3, ?4)",
        params![membre_id, date_paiement.to_string(), total, mode],
    )?;
    let paiement_id = tx.last_insert_rowid();

    let numero = recus::numero_suivant(&tx, date_paiement.year())?;
    tx.execute(
        "UPDATE paiements SET numero_recu = ?1 WHERE id = ?2",
        params![numero, paiement_id],
    )?;

    for part in &plan.affectations {
        if part.adhesion {
            tx.execute(
                "INSERT INTO affectations (paiement_id, echeance_id, adhesion_id, montant)
                 VALUES (?1, NULL, ?2, ?3)",
                params![paiement_id, membre_id, part.montant],
            )?;
        } else {
            tx.execute(
                "INSERT INTO affectations (paiement_id, echeance_id, adhesion_id, montant)
                 VALUES (?1, ?2, NULL, ?3)",
                params![paiement_id, part.echeance_id, part.montant],
            )?;
        }
    }

    // GARDE-FOU : l'invariant doit tenir avant de valider la transaction.
    let incoherents: i64 =
        tx.query_row("SELECT COUNT(*) FROM v_paiements_incoherents", [], |l| {
            l.get(0)
        })?;
    if incoherents > 0 {
        return Err(Erreur::Incoherence);
    }

    tx.commit()?;
    Ok(Paiement {
        id: paiement_id,
        numero_recu: numero,
        montant_total: total,
        affectations: plan.affectations,
    })
}

/// Versements d'un membre, du plus récent au plus ancien, avec les mois que
/// chacun a couverts. Une seule requête : on ne relit pas les affectations
/// paiement par paiement.
pub fn historique_paiements(
    con: &Connection,
    membre_id: i64,
) -> Result<Vec<PaiementHistorique>, Erreur> {
    let mut stmt = con.prepare(
        "SELECT p.id, p.date_paiement, p.montant_total, p.mode, p.numero_recu,
                a.montant,
                COALESCE(e.annee, CAST(strftime('%Y', ad.date_adhesion) AS INTEGER)),
                COALESCE(e.mois, 0),
                CASE WHEN a.adhesion_id IS NULL THEN 0 ELSE 1 END
           FROM paiements p
           LEFT JOIN affectations a ON a.paiement_id = p.id
           LEFT JOIN echeances e    ON e.id = a.echeance_id
           LEFT JOIN adhesions ad   ON ad.membre_id = a.adhesion_id
          WHERE p.membre_id = ?1
          ORDER BY date(p.date_paiement) DESC, p.id DESC, e.annee, e.mois",
    )?;

    let lignes = stmt.query_map(params![membre_id], |l| {
        Ok((
            PaiementHistorique {
                id: l.get(0)?,
                date_paiement: l.get(1)?,
                montant_total: l.get(2)?,
                mode: l.get(3)?,
                numero_recu: l.get(4)?,
                affectations: Vec::new(),
            },
            l.get::<_, Option<i64>>(5)?,
            l.get::<_, Option<i32>>(6)?,
            l.get::<_, Option<u32>>(7)?,
            l.get::<_, i64>(8)?,
        ))
    })?;

    let mut resultat: Vec<PaiementHistorique> = Vec::new();
    for ligne in lignes {
        let (paiement, montant, annee, mois, adhesion) = ligne?;
        let nouveau = resultat.last().map(|p| p.id) != Some(paiement.id);
        if nouveau {
            resultat.push(paiement);
        }
        if let (Some(montant), Some(annee), Some(mois)) = (montant, annee, mois) {
            if let Some(courant) = resultat.last_mut() {
                courant.affectations.push(Ventilation {
                    // L'échéance n'est pas nécessaire à l'affichage de la fiche.
                    echeance_id: 0,
                    annee,
                    mois,
                    montant,
                    adhesion: adhesion == 1,
                });
            }
        }
    }
    Ok(resultat)
}

/// Supprime un versement et libère les mois qu'il couvrait.
///
/// Décision D9 : l'annulation est permise (une erreur de saisie doit pouvoir
/// se corriger), mais le **numéro de reçu reste consommé** — `sequences`
/// n'est jamais décrémenté, donc un reçu supprimé ne peut pas être réattribué
/// à un autre versement.
///
/// L'exercice créé par une anticipation **reste en place**, même s'il ne
/// contient plus aucun versement. Le supprimer emporterait ses échéances, et
/// avec elles les affectations d'autres versements ; une campagne ouverte ne
/// se referme donc pas parce qu'un versement est annulé : ses douze mois
/// vides attendent le versement suivant.
pub fn supprimer_paiement(con: &mut Connection, paiement_id: i64) -> Result<(), Erreur> {
    let tx = con.transaction()?;

    let existe: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM paiements WHERE id = ?1)",
        params![paiement_id],
        |l| l.get(0),
    )?;
    if !existe {
        return Err(Erreur::PaiementInconnu(paiement_id));
    }

    // Suppression explicite des affectations : on ne dépend pas du réglage
    // `foreign_keys` de la connexion pour libérer les échéances.
    tx.execute(
        "DELETE FROM affectations WHERE paiement_id = ?1",
        params![paiement_id],
    )?;
    tx.execute("DELETE FROM paiements WHERE id = ?1", params![paiement_id])?;

    // Le contrôle reste actif après suppression : aucun versement ne doit
    // sortir incohérent de la transaction.
    let incoherents: i64 =
        tx.query_row("SELECT COUNT(*) FROM v_paiements_incoherents", [], |l| {
            l.get(0)
        })?;
    if incoherents > 0 {
        return Err(Erreur::Incoherence);
    }

    tx.commit()?;
    Ok(())
}

/// Grille des échéances d'un membre sur un exercice, dans l'ordre des mois.
///
/// Toujours les douze cases d'un exercice complet : un mois hors période
/// d'adhésion est renvoyé avec `assujetti = false` et des montants nuls, plutôt
/// que supprimé. Le montant dû est celui du membre (tarif majoré compris).
/// `date_reference` est la date à laquelle on juge l'échéance échue (elle est
/// injectée pour que les tests ne dépendent pas du jour réel).
pub fn grille_membre(
    con: &Connection,
    membre_id: i64,
    exercice_id: i64,
    date_reference: &str,
) -> Result<Vec<MoisMembre>, Erreur> {
    let reference = NaiveDate::parse_from_str(date_reference, "%Y-%m-%d")
        .map_err(|_| Erreur::DateInvalide(date_reference.to_string()))?;

    let sql = format!(
        "SELECT e.id, e.annee, e.mois, e.date_echeance, ({DU_MEMBRE}) AS du,
                CASE WHEN m.id IS NULL THEN 0 ELSE 1 END AS assujetti,
                IFNULL(pay.paye, 0) AS paye
           FROM echeances e
           LEFT JOIN membres m
             ON m.id = ?1
            AND m.statut = 'actif'
            AND (m.date_entree IS NULL
                 OR substr(m.date_entree, 1, 7) <= substr(e.date_echeance, 1, 7))
            AND (m.date_sortie IS NULL
                 OR substr(m.date_sortie, 1, 7) >= substr(e.date_echeance, 1, 7))
           LEFT JOIN adhesions ad ON ad.membre_id = m.id
           LEFT JOIN (SELECT a.echeance_id AS echeance_id,
                             SUM(a.montant)  AS paye
                        FROM affectations a
                        JOIN paiements p ON p.id = a.paiement_id
                       WHERE p.membre_id = ?1 AND a.echeance_id IS NOT NULL
                       GROUP BY a.echeance_id) pay
             ON pay.echeance_id = e.id
          WHERE e.exercice_id = ?2
          ORDER BY e.annee, e.mois"
    );
    let mut stmt = con.prepare(&sql)?;

    let lignes = stmt.query_map(params![membre_id, exercice_id], |l| {
        let assujetti: i64 = l.get(5)?;
        let montant_du: i64 = l.get(4)?;
        let paye: i64 = l.get(6)?;
        let date_echeance: String = l.get(3)?;
        let (du, paye) = if assujetti == 1 {
            (montant_du, paye)
        } else {
            (0, 0)
        };
        Ok(MoisMembre {
            echeance_id: l.get(0)?,
            annee: l.get(1)?,
            mois: l.get(2)?,
            date_echeance,
            du,
            paye,
            reste: (du - paye).max(0),
            // Rempli après la collecte : la closure de `query_map` ne peut
            // renvoyer qu'une erreur rusqlite, pas une `Erreur` du domaine.
            echue: false,
            assujetti: assujetti == 1,
        })
    })?;

    let mut resultat = Vec::new();
    for ligne in lignes {
        let mut mois = ligne?;
        let jour_echeance = NaiveDate::parse_from_str(&mois.date_echeance, "%Y-%m-%d")
            .map_err(|_| Erreur::DateInvalide(mois.date_echeance.clone()))?;
        mois.echue = jour_echeance <= reference;
        resultat.push(mois);
    }
    Ok(resultat)
}
