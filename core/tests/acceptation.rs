//! Tests d'acceptation du §5.2 de `docs/historique/PLAN_MIGRATION_RUST.md`.
//!
//! Chaque test travaille sur une **copie** de `cotisations_v2.db` : la base
//! migrée n'est jamais modifiée. Si elle manque, lancer `python migrer_v2.py`.

use std::path::PathBuf;

use chrono::{Datelike, NaiveDate};
use fonds_core::{
    adhesions, db, erreur::Erreur, membres, noeuds, sauvegardes, tarifs, ventilation,
};
use rusqlite::{params, Connection};

struct Base {
    _dir: tempfile::TempDir,
    chemin: PathBuf,
}

fn base() -> Base {
    let dir = tempfile::tempdir().expect("dossier temporaire");
    let chemin = dir.path().join("cotisations.db");
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("racine du projet")
        .join("cotisations_v2.db");
    std::fs::copy(&source, &chemin).unwrap_or_else(|e| {
        panic!(
            "copie de {} impossible ({e}) : lancer `python migrer_v2.py` d'abord",
            source.display()
        )
    });
    Base { _dir: dir, chemin }
}

fn ouvrir(b: &Base) -> Connection {
    db::ouvrir(&b.chemin).expect("ouverture de la base migrée")
}

fn jour(a: i32, m: u32, j: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(a, m, j).expect("date valide")
}

fn premiere_famille(con: &Connection) -> i64 {
    con.query_row("SELECT id FROM familles ORDER BY id LIMIT 1", [], |l| {
        l.get(0)
    })
    .unwrap()
}

fn creer_membre(
    con: &Connection,
    famille_id: i64,
    nom: &str,
    entree: Option<&str>,
    sortie: Option<&str>,
) -> i64 {
    con.execute(
        "INSERT INTO membres (famille_id, nom, prenom, statut, date_entree, date_sortie)
         VALUES (?1, ?2, 'Test', 'actif', ?3, ?4)",
        params![famille_id, nom, entree, sortie],
    )
    .unwrap();
    con.last_insert_rowid()
}

/// Crée un exercice et matérialise ses échéances, mois par mois.
fn creer_exercice(
    con: &Connection,
    libelle: &str,
    debut: NaiveDate,
    fin: NaiveDate,
    montant: i64,
) -> rusqlite::Result<i64> {
    con.execute(
        "INSERT INTO exercices (libelle, date_debut, date_fin, montant_mensuel)
         VALUES (?1, ?2, ?3, ?4)",
        params![libelle, debut.to_string(), fin.to_string(), montant],
    )?;
    let id = con.last_insert_rowid();

    let (mut annee, mut mois) = (debut.year(), debut.month());
    while (annee, mois) <= (fin.year(), fin.month()) {
        let premier = NaiveDate::from_ymd_opt(annee, mois, 1).unwrap();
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

// ------------------------------------------------------------------
//  1. Les goldens de l'historique survivent-ils à la réécriture ?
// ------------------------------------------------------------------
#[test]
fn les_goldens_de_l_historique_sont_preserves() {
    let b = base();
    let con = ouvrir(&b);

    let compte = |table: &str| -> i64 {
        con.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |l| l.get(0))
            .unwrap()
    };
    assert_eq!(compte("clans"), 7);
    assert_eq!(compte("grandes_familles"), 46);
    assert_eq!(compte("lignees"), 46);
    assert_eq!(compte("familles"), 391);
    assert_eq!(compte("membres"), 599);
    assert_eq!(compte("paiements"), 227);
    assert_eq!(compte("affectations"), 1_805);

    let total: i64 = con
        .query_row("SELECT SUM(montant) FROM affectations", [], |l| l.get(0))
        .unwrap();
    assert_eq!(total, 1_807_000, "le total historique doit être intact");

    let incoherents: i64 = con
        .query_row("SELECT COUNT(*) FROM v_paiements_incoherents", [], |l| {
            l.get(0)
        })
        .unwrap();
    assert_eq!(incoherents, 0);
}

// ------------------------------------------------------------------
//  2. P01 : un exercice décalé crédite avril→novembre, et refuse
//     décembre→mars tant qu'ils ne sont pas échus.
// ------------------------------------------------------------------
#[test]
fn exercice_decale_credite_les_bons_mois() {
    let b = base();
    let mut con = ouvrir(&b);
    let famille = premiere_famille(&con);
    let exercice = creer_exercice(
        &con,
        "Exercice 2031-2032",
        jour(2031, 4, 1),
        jour(2032, 3, 31),
        1_000,
    )
    .expect("exercice créé");

    let membre = creer_membre(&con, famille, "ZZDECALE", Some("2030-12-01"), None);
    let paiement = ventilation::ventiler(
        &mut con,
        membre,
        exercice,
        8_000,
        jour(2031, 11, 10),
        "especes",
    )
    .expect("8 000 F = 8 mois échus");

    let mois: Vec<(i32, u32)> = paiement
        .affectations
        .iter()
        .map(|v| (v.annee, v.mois))
        .collect();
    assert_eq!(
        mois,
        vec![
            (2031, 4),
            (2031, 5),
            (2031, 6),
            (2031, 7),
            (2031, 8),
            (2031, 9),
            (2031, 10),
            (2031, 11)
        ],
        "les 8 premiers mois doivent être avril→novembre, pas janvier→août"
    );

    // 12 000 F paie désormais les douze mois : l'anticipation est permise,
    // décembre→mars compris (demande du client).
    let autre = creer_membre(&con, famille, "ZZDECALE2", Some("2030-12-01"), None);
    let anticipe = ventilation::ventiler(
        &mut con,
        autre,
        exercice,
        12_000,
        jour(2031, 11, 10),
        "especes",
    )
    .expect("12 000 F = les douze mois de l'exercice");
    assert_eq!(anticipe.affectations.len(), 12);
    assert_eq!(
        (
            anticipe.affectations[11].annee,
            anticipe.affectations[11].mois
        ),
        (2032, 3),
        "le dernier mois est mars 2032, pas janvier"
    );

    // Au-delà de l'exercice et du suivant (24 mois), le surplus est refusé.
    let troisieme = creer_membre(&con, famille, "ZZDECALE3", Some("2030-12-01"), None);
    match ventilation::ventiler(
        &mut con,
        troisieme,
        exercice,
        25_000,
        jour(2031, 11, 10),
        "especes",
    ) {
        Err(Erreur::Reliquat(total, reste)) => {
            assert_eq!((total, reste), (25_000, 1_000), "24 mois connus seulement");
        }
        autre_resultat => panic!("attendu Reliquat, obtenu {autre_resultat:?}"),
    }
}

// ------------------------------------------------------------------
//  3. Un mois civil ne peut pas appartenir à deux exercices.
// ------------------------------------------------------------------
#[test]
fn un_mois_ne_peut_appartenir_a_deux_exercices() {
    let b = base();
    let con = ouvrir(&b);
    // 2026 est déjà couvert par l'exercice civil migré.
    let resultat = creer_exercice(
        &con,
        "Chevauchement",
        jour(2026, 7, 1),
        jour(2027, 6, 30),
        1_000,
    );
    assert!(
        resultat.is_err(),
        "rattacher juillet 2026 à un second exercice doit être refusé"
    );
}

// ------------------------------------------------------------------
//  4. Mois partiel, puis solde.
// ------------------------------------------------------------------
#[test]
fn mois_partiel_puis_solde() {
    let b = base();
    let mut con = ouvrir(&b);
    let famille = premiere_famille(&con);
    let exercice = creer_exercice(
        &con,
        "Exercice 2030",
        jour(2030, 1, 1),
        jour(2030, 12, 31),
        1_000,
    )
    .expect("exercice créé");
    let membre = creer_membre(&con, famille, "ZZPARTIEL", Some("2030-01-01"), None);

    let premier = ventilation::ventiler(
        &mut con,
        membre,
        exercice,
        600,
        jour(2030, 11, 10),
        "especes",
    )
    .expect("600 F acceptés");
    assert_eq!(premier.affectations.len(), 1);
    assert_eq!(premier.affectations[0].montant, 600);

    let solde = ventilation::solde(&con, membre, exercice)
        .unwrap()
        .expect("membre assujetti");
    assert_eq!(
        (solde.paye, solde.reste, solde.mois_a_jour),
        (600, 11_400, 0)
    );

    let second = ventilation::ventiler(
        &mut con,
        membre,
        exercice,
        400,
        jour(2030, 11, 10),
        "especes",
    )
    .expect("le complément solde le mois");
    assert_eq!(second.affectations[0].montant, 400);

    let solde = ventilation::solde(&con, membre, exercice).unwrap().unwrap();
    assert_eq!(
        (solde.paye, solde.reste, solde.mois_a_jour),
        (1_000, 11_000, 1)
    );
}

// ------------------------------------------------------------------
//  5. D4 : numéros stables, jamais réattribués.
// ------------------------------------------------------------------
#[test]
fn numeros_de_recu_stables_et_jamais_reutilises() {
    let b = base();
    let mut con = ouvrir(&b);
    let famille = premiere_famille(&con);
    let exercice = creer_exercice(
        &con,
        "Exercice 2033",
        jour(2033, 1, 1),
        jour(2033, 12, 31),
        1_000,
    )
    .expect("exercice créé");
    let membre = creer_membre(&con, famille, "ZZRECU", Some("2033-01-01"), None);

    let premier = ventilation::ventiler(
        &mut con,
        membre,
        exercice,
        1_000,
        jour(2033, 11, 10),
        "especes",
    )
    .expect("paiement accepté");
    assert_eq!(premier.numero_recu, "RECU-2033-000001");

    // Deux impressions du même reçu portent le même numéro : il est en base.
    let relu: String = con
        .query_row(
            "SELECT numero_recu FROM paiements WHERE id = ?1",
            params![premier.id],
            |l| l.get(0),
        )
        .unwrap();
    assert_eq!(relu, premier.numero_recu);

    con.execute("DELETE FROM paiements WHERE id = ?1", params![premier.id])
        .expect("suppression du versement");

    let second = ventilation::ventiler(
        &mut con,
        membre,
        exercice,
        1_000,
        jour(2033, 11, 10),
        "especes",
    )
    .expect("nouveau paiement accepté");
    assert_eq!(
        second.numero_recu, "RECU-2033-000002",
        "le numéro du paiement supprimé ne doit pas être réutilisé"
    );
}

// ------------------------------------------------------------------
//  6. D9 : suppressions protégées.
// ------------------------------------------------------------------
#[test]
fn suppressions_protegees() {
    let b = base();
    let mut con = ouvrir(&b);
    let famille = premiere_famille(&con);
    let exercice = creer_exercice(
        &con,
        "Exercice 2034",
        jour(2034, 1, 1),
        jour(2034, 12, 31),
        1_000,
    )
    .expect("exercice créé");
    let membre = creer_membre(&con, famille, "ZZSUPPR", Some("2034-01-01"), None);

    ventilation::ventiler(
        &mut con,
        membre,
        exercice,
        1_000,
        jour(2034, 11, 10),
        "especes",
    )
    .expect("paiement accepté");

    assert!(
        con.execute("DELETE FROM membres WHERE id = ?1", params![membre])
            .is_err(),
        "un membre ayant des paiements ne peut pas être supprimé"
    );
    assert!(
        con.execute("DELETE FROM exercices WHERE id = ?1", params![exercice])
            .is_err(),
        "un exercice dont une échéance est réglée ne peut pas être supprimé"
    );
}

// ------------------------------------------------------------------
//  7. P05 : un parent hors de la famille est refusé, avec un message clair.
// ------------------------------------------------------------------
#[test]
fn parent_hors_de_la_famille_refuse() {
    let b = base();
    let con = ouvrir(&b);

    let mut stmt = con
        .prepare("SELECT id FROM familles ORDER BY id LIMIT 2")
        .unwrap();
    let familles: Vec<i64> = stmt
        .query_map([], |l| l.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    drop(stmt);
    assert_eq!(familles.len(), 2);

    let pere = creer_membre(&con, familles[0], "ZZPERE", None, None);
    let enfant = creer_membre(&con, familles[1], "ZZENFANT", None, None);

    match con.execute(
        "UPDATE membres SET parent_id = ?1 WHERE id = ?2",
        params![pere, enfant],
    ) {
        Err(rusqlite::Error::SqliteFailure(_, Some(message))) => {
            assert!(
                message.contains("même famille"),
                "message inattendu : {message}"
            );
        }
        autre => panic!("un parent d'une autre famille doit être refusé : {autre:?}"),
    }
}

// ------------------------------------------------------------------
//  8. D7 : la date de sortie borne les échéances dues.
// ------------------------------------------------------------------
#[test]
fn date_de_sortie_borne_les_echeances_dues() {
    let b = base();
    let con = ouvrir(&b);
    let famille = premiere_famille(&con);
    let exercice = creer_exercice(
        &con,
        "Exercice 2035",
        jour(2035, 1, 1),
        jour(2035, 12, 31),
        1_000,
    )
    .expect("exercice créé");
    let membre = creer_membre(
        &con,
        famille,
        "ZZSORTI",
        Some("2035-01-01"),
        Some("2035-06-30"),
    );

    let solde = ventilation::solde(&con, membre, exercice)
        .unwrap()
        .expect("membre assujetti sur la période");
    assert_eq!(solde.mois_dus, 6, "janvier→juin seulement");
    assert_eq!(solde.du, 6_000);
}

// ------------------------------------------------------------------
//  9. L'autodiagnostic de démarrage ne signale que l'historique connu.
// ------------------------------------------------------------------
#[test]
fn autodiagnostic_ne_signale_que_les_depassements_historiques() {
    let b = base();
    let con = ouvrir(&b);
    let alertes = db::autodiagnostic(&con).expect("diagnostic");
    assert_eq!(alertes.len(), 1, "alertes inattendues : {alertes:?}");
    assert!(alertes[0].contains("au-delà du dû"), "{alertes:?}");
}

/// La répartition prévisionnelle annonce ce que le versement couvrirait, sans
/// écrire une seule ligne : c'est ce que la feuille affiche pendant la frappe.
#[test]
fn le_plan_annonce_les_mois_y_compris_l_anticipation_sans_ecrire() {
    let b = base();
    let con = ouvrir(&b);
    let membre = creer_membre(
        &con,
        premiere_famille(&con),
        "Plan",
        Some("2027-01-01"),
        None,
    );
    // 2027 : les exercices 2024 à 2026 existent déjà dans la base, et leurs
    // bornes sont uniques.
    let exercice = creer_exercice(
        &con,
        "Plan 2027",
        jour(2027, 1, 1),
        jour(2027, 12, 31),
        1_000,
    )
    .expect("exercice de test");

    // Au 15 juillet 2027, sept mois sont échus : janvier → juillet.
    let date = jour(2027, 7, 15);
    let plan = ventilation::plan_ventilation(&con, membre, exercice, 5_500, date).unwrap();
    assert_eq!(
        plan.affectations.len(),
        6,
        "janvier à mai pleins, puis 500 F sur juin"
    );
    assert_eq!(plan.affectations[0].mois, 1);
    assert_eq!(plan.affectations[5].mois, 6);
    assert_eq!(plan.affectations[5].montant, 500);
    assert_eq!(plan.ventile, 5_500);
    assert_eq!(plan.reliquat, 0);

    // 9 000 F : l'anticipation couvre février et mars en plus des sept mois
    // échus, et il ne reste rien sans imputation.
    let anticipe = ventilation::plan_ventilation(&con, membre, exercice, 9_000, date).unwrap();
    assert_eq!(anticipe.ventile, 9_000);
    assert_eq!(anticipe.reliquat, 0);
    assert_eq!(
        (
            anticipe.affectations[8].annee,
            anticipe.affectations[8].mois
        ),
        (2027, 9)
    );

    // 25 000 F dépassent les deux exercices connus (2027 et 2028 créé) :
    // 1 000 F resteraient sans imputation.
    let trop = ventilation::plan_ventilation(&con, membre, exercice, 25_000, date).unwrap();
    assert_eq!(trop.ventile, 24_000);
    assert_eq!(trop.reliquat, 1_000);

    // Rien n'a été écrit.
    let paiements: i64 = con
        .query_row(
            "SELECT COUNT(*) FROM paiements WHERE membre_id = ?1",
            params![membre],
            |l| l.get(0),
        )
        .unwrap();
    assert_eq!(paiements, 0, "le plan n'écrit aucun paiement");

    // Aucun mois échu au 31 décembre 2026 : le versement part en anticipation
    // sur janvier 2027, il n'est pas refusé.
    let anticipe_tot =
        ventilation::plan_ventilation(&con, membre, exercice, 1_000, jour(2026, 12, 31));
    let anticipe_tot = anticipe_tot.expect("l'anticipation est permise");
    assert_eq!(
        (
            anticipe_tot.affectations[0].annee,
            anticipe_tot.affectations[0].mois
        ),
        (2027, 1)
    );
}

/// La fiche relit les versements d'un membre : du plus récent au plus ancien,
/// avec leur reçu et les mois qu'ils ont couverts, en une seule requête.
#[test]
fn l_historique_liste_les_versements_du_plus_recent_au_plus_ancien() {
    let b = base();
    let mut con = ouvrir(&b);
    let membre = creer_membre(
        &con,
        premiere_famille(&con),
        "Historique",
        Some("2027-01-01"),
        None,
    );
    let exercice = creer_exercice(
        &con,
        "Historique 2027",
        jour(2027, 1, 1),
        jour(2027, 12, 31),
        1_000,
    )
    .expect("exercice de test");

    let premier = ventilation::ventiler(
        &mut con,
        membre,
        exercice,
        2_000,
        jour(2027, 3, 10),
        "especes",
    )
    .expect("mars réglé");
    let second = ventilation::ventiler(
        &mut con,
        membre,
        exercice,
        1_000,
        jour(2027, 4, 10),
        "mobile_money",
    )
    .expect("avril réglé");

    let liste = ventilation::historique_paiements(&con, membre).unwrap();
    assert_eq!(liste.len(), 2, "un bloc par versement");
    assert_eq!(liste[0].id, second.id, "le plus récent en tête");
    assert_eq!(liste[1].id, premier.id);
    assert_eq!(liste[1].montant_total, 2_000);
    assert_eq!(liste[1].mode, "especes");
    assert_eq!(
        liste[1].affectations.len(),
        2,
        "les deux mois couverts sont listés"
    );
    assert_eq!(liste[1].affectations[0].mois, 1);
    assert_eq!(liste[1].affectations[1].mois, 2);
    assert!(
        liste[1].numero_recu.is_some(),
        "chaque versement a son reçu"
    );
    assert_ne!(
        liste[0].numero_recu, liste[1].numero_recu,
        "deux reçus, deux numéros"
    );

    // Un membre sans versement ne doit pas produire de bloc vide.
    let autre = creer_membre(
        &con,
        premiere_famille(&con),
        "SansVersement",
        Some("2027-01-01"),
        None,
    );
    assert!(ventilation::historique_paiements(&con, autre)
        .unwrap()
        .is_empty());
}

/// Annuler un versement libère ses mois, sans jamais rendre son numéro de
/// reçu : le compteur ne redescend pas (D9).
#[test]
fn un_versement_supprime_libere_ses_mois_sans_rendre_son_recu() {
    let b = base();
    let mut con = ouvrir(&b);
    let membre = creer_membre(
        &con,
        premiere_famille(&con),
        "Annulation",
        Some("2027-01-01"),
        None,
    );
    let exercice = creer_exercice(
        &con,
        "Annulation 2027",
        jour(2027, 1, 1),
        jour(2027, 12, 31),
        1_000,
    )
    .expect("exercice de test");

    let paiement = ventilation::ventiler(
        &mut con,
        membre,
        exercice,
        3_000,
        jour(2027, 4, 10),
        "especes",
    )
    .expect("janvier à mars réglés");
    let numero = paiement.numero_recu.clone();
    // Le solde porte sur tout l'exercice : 12 000 F dus, 3 000 F versés.
    let avant = ventilation::solde(&con, membre, exercice).unwrap().unwrap();
    assert_eq!((avant.paye, avant.reste), (3_000, 9_000));

    ventilation::supprimer_paiement(&mut con, paiement.id).expect("annulation");

    let affectations: i64 = con
        .query_row(
            "SELECT COUNT(*) FROM affectations WHERE paiement_id = ?1",
            params![paiement.id],
            |l| l.get(0),
        )
        .unwrap();
    assert_eq!(affectations, 0, "aucune affectation ne survit au versement");
    let apres = ventilation::solde(&con, membre, exercice).unwrap().unwrap();
    assert_eq!(
        (apres.paye, apres.reste),
        (0, 12_000),
        "l'annulation remet l'exercice entier à payer"
    );

    // Le versement suivant prend le numéro d'après, jamais celui du supprimé.
    let suivant = ventilation::ventiler(
        &mut con,
        membre,
        exercice,
        1_000,
        jour(2027, 4, 11),
        "especes",
    )
    .expect("nouveau versement");
    assert_ne!(
        suivant.numero_recu, numero,
        "un reçu supprimé ne revient pas"
    );
    assert_eq!(suivant.numero_recu, "RECU-2027-000002");

    // Un identifiant inconnu est refusé proprement, sans rien casser.
    assert!(matches!(
        ventilation::supprimer_paiement(&mut con, 999_999),
        Err(Erreur::PaiementInconnu(_))
    ));
}

/// La grille de la fiche : douze cases, avec soldé, partiel, échu et à venir.
#[test]
fn la_grille_des_douze_mois_distingue_paye_partiel_et_impaye() {
    let b = base();
    let mut con = ouvrir(&b);
    let exercice = creer_exercice(
        &con,
        "Grille 2027",
        jour(2027, 1, 1),
        jour(2027, 12, 31),
        1_000,
    )
    .expect("exercice de test");
    let membre = creer_membre(
        &con,
        premiere_famille(&con),
        "Grille",
        Some("2027-01-01"),
        None,
    );

    ventilation::ventiler(
        &mut con,
        membre,
        exercice,
        1_500,
        jour(2027, 3, 15),
        "especes",
    )
    .expect("janvier et février");

    let grille =
        ventilation::grille_membre(&con, membre, exercice, "2027-03-20").expect("grille du membre");
    assert_eq!(grille.len(), 12, "un exercice complet a douze cases");
    assert_eq!(
        (
            grille[0].mois,
            grille[0].du,
            grille[0].paye,
            grille[0].reste
        ),
        (1, 1_000, 1_000, 0),
        "janvier est soldé"
    );
    assert_eq!(
        (grille[1].paye, grille[1].reste),
        (500, 500),
        "février est partiel"
    );
    assert_eq!(
        (grille[2].paye, grille[2].reste, grille[2].echue),
        (0, 1_000, true),
        "mars est échu et impayé"
    );
    assert!(!grille[3].echue, "avril n'est pas encore échu au 20 mars");
    assert!(!grille[11].echue, "décembre est à venir");

    // Un membre entré en juillet garde douze cases, dont six hors période.
    let tardif = creer_membre(
        &con,
        premiere_famille(&con),
        "Tardif",
        Some("2027-07-01"),
        None,
    );
    let grille = ventilation::grille_membre(&con, tardif, exercice, "2027-03-20")
        .expect("grille du membre entré en juillet");
    assert_eq!(grille.len(), 12);
    assert!(!grille[0].assujetti, "janvier précède l'entrée");
    assert_eq!((grille[0].du, grille[0].reste), (0, 0));
    assert!(grille[6].assujetti, "juillet est dans la période");
}

// ------------------------------------------------------------------
//  9. Gestion des membres : création, modification, suppression.
// ------------------------------------------------------------------
fn fiche(famille: i64, nom: &str) -> membres::FicheMembre {
    membres::FicheMembre {
        id: None,
        famille_id: famille,
        parent_id: None,
        nom: nom.to_string(),
        prenom: Some("Essai".to_string()),
        telephone: Some("07 00 00 00 00".to_string()),
        sexe: Some("M".to_string()),
        ordre_fratrie: Some(2),
        statut: "actif".to_string(),
        date_entree: Some("2035-01-01".to_string()),
        date_sortie: None,
        notes: None,
    }
}

#[test]
fn un_membre_cree_puis_modifie_garde_ses_champs() {
    let b = base();
    let mut con = ouvrir(&b);
    let famille = premiere_famille(&con);

    let id = membres::enregistrer(&mut con, &fiche(famille, "ZZCRÉÉ")).expect("création");
    let relu = membres::edition(&con, id).expect("relecture");
    assert_eq!(relu.nom, "ZZCRÉÉ");
    assert_eq!(relu.prenom.as_deref(), Some("Essai"));
    assert_eq!(relu.telephone.as_deref(), Some("07 00 00 00 00"));
    assert_eq!(relu.ordre_fratrie, Some(2));

    let mut modifiee = relu.clone();
    modifiee.id = Some(id);
    modifiee.prenom = Some("Corrigé".to_string());
    modifiee.statut = "inactif".to_string();
    modifiee.telephone = None;
    membres::enregistrer(&mut con, &modifiee).expect("modification");

    let relu = membres::edition(&con, id).expect("relecture après modification");
    assert_eq!(relu.prenom.as_deref(), Some("Corrigé"));
    assert_eq!(relu.statut, "inactif");
    assert_eq!(relu.telephone, None, "un champ vidé le reste");

    // Le nom vide est refusé, comme une date hors format ISO.
    let mut sans_nom = fiche(famille, "   ");
    sans_nom.id = None;
    assert!(matches!(
        membres::enregistrer(&mut con, &sans_nom),
        Err(Erreur::ChampRequis(_))
    ));
    let mut date_fausse = fiche(famille, "ZZDATE");
    date_fausse.id = None;
    date_fausse.date_entree = Some("01/01/2035".to_string());
    assert!(matches!(
        membres::enregistrer(&mut con, &date_fausse),
        Err(Erreur::DateMalFormee(_))
    ));
}

#[test]
fn le_parent_est_borne_a_la_famille_et_sans_cycle() {
    let b = base();
    let mut con = ouvrir(&b);

    let mut stmt = con
        .prepare("SELECT id FROM familles ORDER BY id LIMIT 2")
        .unwrap();
    let familles: Vec<i64> = stmt
        .query_map([], |l| l.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    drop(stmt);

    let pere = membres::enregistrer(&mut con, &fiche(familles[0], "ZZPÈRE")).expect("père");
    let mut fils = fiche(familles[0], "ZZFILS");
    fils.parent_id = Some(pere);
    let fils = membres::enregistrer(&mut con, &fils).expect("fils");

    // Un parent d'une autre famille est refusé avant d'atteindre SQLite.
    let mut etranger = fiche(familles[1], "ZZÉTRANGER");
    etranger.parent_id = Some(pere);
    assert!(matches!(
        membres::enregistrer(&mut con, &etranger),
        Err(Erreur::ParentHorsFamille)
    ));

    // Faire du fils le parent du père formerait une boucle.
    let mut boucle = membres::edition(&con, pere).unwrap();
    boucle.parent_id = Some(fils);
    assert!(matches!(
        membres::enregistrer(&mut con, &boucle),
        Err(Erreur::ParentInvalide(_))
    ));

    // Les candidats ne proposent jamais le membre lui-même.
    let candidats = membres::candidats_parent(&con, familles[0], Some(pere)).unwrap();
    assert!(candidats.iter().all(|c| c.id != pere));
    assert!(candidats.iter().any(|c| c.id == fils));
}

#[test]
fn la_suppression_protege_descendants_et_versements() {
    let b = base();
    let mut con = ouvrir(&b);
    let famille = premiere_famille(&con);

    let pere = membres::enregistrer(&mut con, &fiche(famille, "ZZSUPPÈRE")).expect("père");
    let mut enfant = fiche(famille, "ZZENFANT");
    enfant.parent_id = Some(pere);
    let enfant = membres::enregistrer(&mut con, &enfant).expect("enfant");

    match membres::supprimer(&mut con, pere) {
        Err(Erreur::SuppressionRefusee(message)) => assert!(message.contains("descendant")),
        autre => panic!("un membre avec descendant doit être protégé : {autre:?}"),
    }

    let exercice = creer_exercice(
        &con,
        "Suppression 2036",
        jour(2036, 1, 1),
        jour(2036, 12, 31),
        1_000,
    )
    .expect("exercice");
    let payeur = membres::enregistrer(&mut con, &fiche(famille, "ZZPAYEUR")).expect("payeur");
    ventilation::ventiler(
        &mut con,
        payeur,
        exercice,
        1_000,
        jour(2036, 2, 10),
        "especes",
    )
    .expect("versement");
    assert!(matches!(
        membres::supprimer(&mut con, payeur),
        Err(Erreur::SuppressionRefusee(_))
    ));

    // Sans descendant ni versement, la suppression passe.
    membres::supprimer(&mut con, enfant).expect("suppression de l'enfant");
    assert!(matches!(
        membres::edition(&con, enfant),
        Err(Erreur::MembreInconnu(_))
    ));
}

// ------------------------------------------------------------------
// 10. Hiérarchie : créer, renommer, supprimer sans casser la chaîne.
// ------------------------------------------------------------------
#[test]
fn la_hierarchie_se_cree_se_renomme_et_se_protege() {
    let b = base();
    let mut con = ouvrir(&b);

    let clan = noeuds::creer(&mut con, noeuds::Niveau::Clan, None, "ZZCLAN").expect("clan");
    let gf = noeuds::creer(&mut con, noeuds::Niveau::GrandeFamille, Some(clan), "ZZGF")
        .expect("grande famille");
    let lignee =
        noeuds::creer(&mut con, noeuds::Niveau::Lignee, Some(gf), "ZZLIGNEE").expect("lignée");
    let famille = noeuds::creer(&mut con, noeuds::Niveau::Famille, Some(lignee), "ZZFAMILLE")
        .expect("famille");

    // Doublon chez le même parent refusé (sans tenir compte de la casse),
    // et parent obligatoire pour un niveau qui en dépend.
    assert!(matches!(
        noeuds::creer(&mut con, noeuds::Niveau::Clan, None, "zzclan"),
        Err(Erreur::NomDejaPris(_))
    ));
    assert!(matches!(
        noeuds::creer(&mut con, noeuds::Niveau::Famille, None, "ZZORPHELINE"),
        Err(Erreur::ChampRequis(_))
    ));

    noeuds::renommer(&mut con, noeuds::Niveau::Clan, clan, "ZZCLAN2").expect("renommage");
    let nom: String = con
        .query_row("SELECT nom FROM clans WHERE id = ?1", params![clan], |l| {
            l.get(0)
        })
        .unwrap();
    assert_eq!(nom, "ZZCLAN2");

    // Une famille habitée ne se supprime pas, un clan peuplé non plus.
    let habitant = membres::enregistrer(&mut con, &fiche(famille, "ZZHABITANT"))
        .expect("membre dans la famille");
    assert!(matches!(
        noeuds::supprimer(&mut con, noeuds::Niveau::Famille, famille),
        Err(Erreur::SuppressionRefusee(_))
    ));
    assert!(matches!(
        noeuds::supprimer(&mut con, noeuds::Niveau::Clan, clan),
        Err(Erreur::SuppressionRefusee(_))
    ));

    // Vide, la chaîne se supprime du bas vers le haut.
    membres::supprimer(&mut con, habitant).expect("membre retiré");
    noeuds::supprimer(&mut con, noeuds::Niveau::Famille, famille).expect("famille");
    noeuds::supprimer(&mut con, noeuds::Niveau::Lignee, lignee).expect("lignée");
    noeuds::supprimer(&mut con, noeuds::Niveau::GrandeFamille, gf).expect("grande famille");
    noeuds::supprimer(&mut con, noeuds::Niveau::Clan, clan).expect("clan");
}

// ------------------------------------------------------------------
// 11. Tarif : changement en cours d'année, au mois choisi.
// ------------------------------------------------------------------
#[test]
fn un_tarif_change_en_cours_d_annee_ne_vaut_que_pour_les_mois_suivants() {
    let b = base();
    let mut con = ouvrir(&b);
    let famille = premiere_famille(&con);
    let membre = creer_membre(&con, famille, "ZZTARIF", Some("2037-01-01"), None);
    let exercice = creer_exercice(
        &con,
        "Tarif 2037",
        jour(2037, 1, 1),
        jour(2037, 12, 31),
        1_000,
    )
    .expect("exercice");

    // Janvier et février réglés à l'ancien tarif, le 15 mars.
    ventilation::ventiler(
        &mut con,
        membre,
        exercice,
        2_000,
        jour(2037, 3, 15),
        "especes",
    )
    .expect("janvier et février");

    let change = tarifs::changer(&mut con, exercice, 1_500, "2037-04-01").expect("changement");
    assert_eq!((change.annee_effet, change.mois_effet), (2037, 4));
    assert_eq!(change.modifies, 9, "avril à décembre");
    assert_eq!(change.conserves, 3, "janvier à mars gardent 1 000");

    let grille =
        ventilation::grille_membre(&con, membre, exercice, "2037-03-20").expect("grille du membre");
    assert_eq!(grille[0].du, 1_000, "janvier garde l'ancien tarif");
    assert_eq!(grille[2].du, 1_000, "mars, pourtant impayé, garde 1 000");
    assert_eq!(grille[3].du, 1_500, "avril prend le nouveau tarif");
    assert_eq!(grille[11].du, 1_500);

    let solde = ventilation::solde(&con, membre, exercice).unwrap().unwrap();
    assert_eq!(solde.du, 3_000 + 9 * 1_500);
    assert_eq!(solde.paye, 2_000);
    assert_eq!(solde.reste, 1_000 + 9 * 1_500);

    // Tout régler, puis changer encore : aucun mois réglé ne bouge.
    ventilation::ventiler(
        &mut con,
        membre,
        exercice,
        solde.reste,
        jour(2037, 12, 31),
        "especes",
    )
    .expect("solde complet");
    let apres =
        tarifs::changer(&mut con, exercice, 2_000, "2037-04-01").expect("second changement");
    assert_eq!(apres.modifies, 0, "aucun mois déjà réglé ne change");
    assert_eq!(apres.conserves, 12, "les douze mois restent à leur montant");
    let grille = ventilation::grille_membre(&con, membre, exercice, "2037-12-31")
        .expect("grille après second changement");
    assert!(grille.iter().all(|m| m.du <= 1_500));

    // Le mois d'effet doit appartenir à l'exercice, et le tarif être positif.
    assert!(matches!(
        tarifs::changer(&mut con, exercice, 1_000, "2038-01-01"),
        Err(Erreur::ChampIncoherent(_))
    ));
    assert!(matches!(
        tarifs::changer(&mut con, exercice, 0, "2037-06-01"),
        Err(Erreur::TarifInvalide)
    ));
}

// ------------------------------------------------------------------
//  13. Sauvegarde : la copie relue remet la base dans son état, et l'état
//      courant est sauvegardé avant d'être écrasé.
// ------------------------------------------------------------------
#[test]
fn sauvegarde_puis_restauration_revient_a_l_etat_de_la_copie() {
    let b = base();
    let mut con = ouvrir(&b);
    let famille = premiere_famille(&con);
    creer_membre(&con, famille, "ZZSAUVE", None, None);

    let copie = sauvegardes::sauvegarder(&con, &b.chemin).expect("sauvegarde");
    assert!(copie.nom.starts_with("cotisations_"));
    assert!(std::path::Path::new(&copie.chemin).is_file());
    assert!(copie.octets > 0);

    // Une écriture après la copie doit disparaître à la restauration.
    creer_membre(&con, famille, "ZZAPRES", None, None);
    let apres: i64 = con
        .query_row(
            "SELECT COUNT(*) FROM membres WHERE nom = 'ZZAPRES'",
            [],
            |l| l.get(0),
        )
        .unwrap();
    assert_eq!(apres, 1);

    let secours = sauvegardes::restaurer(&mut con, std::path::Path::new(&copie.chemin), &b.chemin)
        .expect("restauration");
    assert!(
        std::path::Path::new(&secours.chemin).is_file(),
        "l'état courant est sauvegardé avant d'être écrasé"
    );

    let garde: i64 = con
        .query_row(
            "SELECT COUNT(*) FROM membres WHERE nom = 'ZZSAUVE'",
            [],
            |l| l.get(0),
        )
        .unwrap();
    assert_eq!(garde, 1, "le membre d'avant la copie est revenu");
    let efface: i64 = con
        .query_row(
            "SELECT COUNT(*) FROM membres WHERE nom = 'ZZAPRES'",
            [],
            |l| l.get(0),
        )
        .unwrap();
    assert_eq!(efface, 0, "l'écriture d'après la copie a disparu");

    // La liste retrouve les deux copies, la plus récente d'abord.
    let liste = sauvegardes::lister(&b.chemin).expect("liste");
    assert!(liste.iter().any(|s| s.nom == copie.nom));
    assert!(liste.iter().any(|s| s.nom == secours.nom));
    assert!(
        liste.windows(2).all(|paire| paire[0].nom >= paire[1].nom),
        "la plus récente d'abord"
    );
}

// ------------------------------------------------------------------
//  14. D9 : une copie abîmée, un schéma v1 ou un nom hors du dossier sont
//      refusés avant toute écriture.
// ------------------------------------------------------------------
#[test]
fn une_copie_abimee_est_refusee_sans_toucher_a_la_base() {
    let b = base();
    let mut con = ouvrir(&b);
    let famille = premiere_famille(&con);
    creer_membre(&con, famille, "ZZINTACT", None, None);

    let dossier = sauvegardes::dossier(&b.chemin);
    std::fs::create_dir_all(&dossier).expect("dossier des sauvegardes");

    // Fichier qui n'est pas une base du tout.
    let illisible = dossier.join("cotisations_abimee.db");
    std::fs::write(&illisible, b"ceci n'est pas une base").expect("écriture du faux");

    // Base valide, mais d'ancien schéma (v1) : c'est le cas de la sauvegarde
    // Python `sauvegardes/cotisations_2026-11-10.db`.
    let ancienne = dossier.join("cotisations_v1.db");
    {
        let v1 = Connection::open(&ancienne).expect("base v1");
        v1.execute_batch("PRAGMA user_version = 1; CREATE TABLE marqueur (x INTEGER);")
            .expect("schéma v1");
    }

    for chemin in [&illisible, &ancienne] {
        match sauvegardes::restaurer(&mut con, chemin, &b.chemin) {
            Err(Erreur::RestaurationRefusee(_)) => {}
            autre => panic!(
                "copie refusée attendue pour {} : {autre:?}",
                chemin.display()
            ),
        }
    }

    let membres: i64 = con
        .query_row("SELECT COUNT(*) FROM membres", [], |l| l.get(0))
        .unwrap();
    assert!(membres > 0, "la base vivante est intacte");

    // Le nom vient de l'interface : aucune traversée de chemin acceptée.
    for nom in [
        "../cotisations.db",
        "..\\cotisations.db",
        "absente.db",
        "x.txt",
    ] {
        assert!(
            matches!(
                sauvegardes::chemin_de(&b.chemin, nom),
                Err(Erreur::RestaurationRefusee(_))
            ),
            "nom refusé attendu : {nom}"
        );
    }
}

// ------------------------------------------------------------------
//  15. Le dossier ne grossit pas sans fin : seules les cinq copies les plus
//      récentes restent, et rien d'autre n'est effacé.
// ------------------------------------------------------------------
#[test]
fn les_copies_au_dela_de_cinq_sont_effacees() {
    let b = base();
    let con = ouvrir(&b);

    // Une copie déposée par un autre outil ne doit jamais être touchée.
    let dossier = sauvegardes::dossier(&b.chemin);
    std::fs::create_dir_all(&dossier).expect("dossier");
    let etranger = dossier.join("avant_correction_noms_20261109_134410.db");
    std::fs::write(&etranger, b"pas une base, mais pas a nous").expect("dépôt");

    let mut creees = Vec::new();
    for _ in 0..7 {
        // Un écart réel entre les fichiers : le tri se fait sur la date.
        std::thread::sleep(std::time::Duration::from_millis(5));
        creees.push(sauvegardes::sauvegarder(&con, &b.chemin).unwrap().nom);
    }

    let effacees = sauvegardes::purger(&b.chemin).expect("purge");
    assert_eq!(effacees, 2, "les deux copies au-delà des cinq");
    assert!(etranger.is_file(), "le fichier étranger est intact");

    let restantes: Vec<String> = sauvegardes::lister(&b.chemin)
        .unwrap()
        .into_iter()
        .map(|s| s.nom)
        .collect();
    assert_eq!(restantes.len(), 5, "l'écran ne voit que les cinq copies");
    for vieille in &creees[..2] {
        assert!(
            !restantes.contains(vieille),
            "la plus ancienne est partie : {vieille}"
        );
    }
    for recente in &creees[2..] {
        assert!(
            restantes.contains(recente),
            "les cinq dernières restent : {recente}"
        );
    }
}

// ------------------------------------------------------------------
//  16. Règle du client : droit d'adhésion et six premiers mois à 2 000 F.
// ------------------------------------------------------------------
fn fiche_inscrite(famille: i64, nom: &str, entree: &str) -> membres::FicheMembre {
    membres::FicheMembre {
        id: None,
        famille_id: famille,
        parent_id: None,
        nom: nom.to_string(),
        prenom: Some("Nouveau".to_string()),
        telephone: None,
        sexe: None,
        ordre_fratrie: None,
        statut: "actif".to_string(),
        date_entree: Some(entree.to_string()),
        date_sortie: None,
        notes: None,
    }
}

fn id_exercice(con: &Connection, debut: &str) -> Option<i64> {
    con.query_row(
        "SELECT id FROM exercices WHERE date_debut = ?1",
        params![debut],
        |l| l.get(0),
    )
    .ok()
}

#[test]
fn un_nouveau_membre_inscrit_en_janvier_paie_vingt_mille_francs() {
    let b = base();
    let mut con = ouvrir(&b);
    let famille = premiere_famille(&con);
    let exercice = creer_exercice(
        &con,
        "Campagne 2037",
        jour(2037, 1, 1),
        jour(2037, 12, 31),
        1_000,
    )
    .expect("exercice");
    let membre = membres::enregistrer(&mut con, &fiche_inscrite(famille, "ZZADH", "2037-01-01"))
        .expect("création");

    let droit = adhesions::lire(&con, membre)
        .expect("lecture du droit")
        .expect("tout nouveau membre a un droit d'adhésion");
    assert_eq!((droit.droit, droit.reste), (2_000, 2_000));

    let solde = ventilation::solde(&con, membre, exercice)
        .expect("solde")
        .expect("membre assujetti");
    assert_eq!(solde.du, 18_000, "six mois à 2 000 F puis six à 1 000 F");

    let paiement = ventilation::ventiler(
        &mut con,
        membre,
        exercice,
        20_000,
        jour(2037, 1, 5),
        "especes",
    )
    .expect("20 000 F = le droit et l'année");

    assert!(
        paiement.affectations[0].adhesion,
        "le droit est servi en premier"
    );
    assert_eq!(paiement.affectations[0].montant, 2_000);
    assert_eq!(paiement.affectations.len(), 13, "le droit puis douze mois");
    assert_eq!(
        (
            paiement.affectations[1].mois,
            paiement.affectations[1].montant
        ),
        (1, 2_000)
    );
    assert_eq!(
        (
            paiement.affectations[7].mois,
            paiement.affectations[7].montant
        ),
        (7, 1_000),
        "juillet repasse au tarif de droit commun"
    );

    assert_eq!(adhesions::lire(&con, membre).unwrap().unwrap().reste, 0);
    assert_eq!(
        ventilation::solde(&con, membre, exercice)
            .unwrap()
            .unwrap()
            .reste,
        0
    );
}

#[test]
fn un_nouveau_membre_inscrit_en_aout_paie_deux_mille_jusqu_en_janvier() {
    let b = base();
    let mut con = ouvrir(&b);
    let famille = premiere_famille(&con);
    let exercice = creer_exercice(
        &con,
        "Campagne 2037",
        jour(2037, 1, 1),
        jour(2037, 12, 31),
        1_000,
    )
    .expect("exercice");
    let membre = membres::enregistrer(&mut con, &fiche_inscrite(famille, "ZZAOÛT", "2037-08-10"))
        .expect("création");

    // Rien n'est dû avant l'adhésion, et le mois d'août est bien facturé
    // (l'échéance tombe le 1er, l'entrée le 10).
    let grille = ventilation::grille_membre(&con, membre, exercice, "2037-08-15").expect("grille");
    assert!(!grille[6].assujetti, "juillet précède l'adhésion");
    assert!(grille[7].assujetti, "août est le mois d'entrée");
    assert_eq!(grille[7].du, 2_000, "premier mois au tarif majoré");
    assert_eq!(grille[11].du, 2_000, "décembre encore majoré");

    let paiement = ventilation::ventiler(
        &mut con,
        membre,
        exercice,
        20_000,
        jour(2037, 8, 10),
        "especes",
    )
    .expect("20 000 F = le droit et douze mois depuis l'adhésion");

    assert_eq!(paiement.affectations.len(), 13);
    assert!(paiement.affectations[0].adhesion);
    assert_eq!(
        (
            paiement.affectations[1].annee,
            paiement.affectations[1].mois
        ),
        (2037, 8)
    );
    let dernier = paiement.affectations.last().unwrap();
    assert_eq!(
        (dernier.annee, dernier.mois, dernier.montant),
        (2038, 7, 1_000),
        "septembre 2037 → juillet 2038 couverts"
    );

    // L'exercice 2038 a été créé par le versement, au tarif de droit commun.
    let ex_2038 = id_exercice(&con, "2038-01-01").expect("exercice 2038 créé");
    let janvier: i64 = con
        .query_row(
            "SELECT montant_du FROM echeances WHERE annee = 2038 AND mois = 1",
            [],
            |l| l.get(0),
        )
        .unwrap();
    assert_eq!(janvier, 1_000, "l'échéance est au tarif général");

    let solde = ventilation::solde(&con, membre, ex_2038)
        .unwrap()
        .expect("membre assujetti en 2038");
    assert_eq!(solde.du, 13_000, "janvier à 2 000 puis onze mois à 1 000");
}

#[test]
fn les_six_mois_majores_ne_se_renouvellent_pas() {
    let b = base();
    let mut con = ouvrir(&b);
    let famille = premiere_famille(&con);
    let exercice = creer_exercice(
        &con,
        "Campagne 2037",
        jour(2037, 1, 1),
        jour(2037, 12, 31),
        1_000,
    )
    .expect("exercice");
    let membre = membres::enregistrer(&mut con, &fiche_inscrite(famille, "ZZAPRÈS", "2037-01-01"))
        .expect("création");

    // Janvier 2038 est le dix-neuvième mois : tarif de droit commun, et aucun
    // nouveau droit d'adhésion.
    ventilation::ventiler(
        &mut con,
        membre,
        exercice,
        20_000,
        jour(2037, 1, 5),
        "especes",
    )
    .expect("paiement complet de l'année d'adhésion");
    let ex_2038 = creer_exercice(
        &con,
        "Campagne 2038",
        jour(2038, 1, 1),
        jour(2038, 12, 31),
        1_000,
    )
    .expect("exercice 2038");
    let grille = ventilation::grille_membre(&con, membre, ex_2038, "2038-02-01").expect("grille");
    assert_eq!(grille[0].du, 1_000, "janvier 2038 au tarif normal");
    assert_eq!(grille[11].du, 1_000);
    let droit = adhesions::lire(&con, membre).unwrap().unwrap();
    assert_eq!(droit.reste, 0, "un seul droit d'adhésion, déjà réglé");
}

#[test]
fn le_droit_d_adhesion_se_paie_en_deux_versements() {
    let b = base();
    let mut con = ouvrir(&b);
    let famille = premiere_famille(&con);
    let exercice = creer_exercice(
        &con,
        "Campagne 2037",
        jour(2037, 1, 1),
        jour(2037, 12, 31),
        1_000,
    )
    .expect("exercice");
    let membre = membres::enregistrer(&mut con, &fiche_inscrite(famille, "ZZDEUX", "2037-01-01"))
        .expect("création");

    let premier = ventilation::ventiler(
        &mut con,
        membre,
        exercice,
        1_000,
        jour(2037, 1, 5),
        "especes",
    )
    .expect("acompte sur le droit");
    assert_eq!(premier.affectations.len(), 1);
    assert!(premier.affectations[0].adhesion);
    assert_eq!(premier.affectations[0].montant, 1_000);
    assert_eq!(adhesions::lire(&con, membre).unwrap().unwrap().reste, 1_000);

    ventilation::ventiler(
        &mut con,
        membre,
        exercice,
        1_000,
        jour(2037, 1, 20),
        "especes",
    )
    .expect("solde du droit");
    let droit = adhesions::lire(&con, membre).unwrap().unwrap();
    assert_eq!((droit.paye, droit.reste), (2_000, 0));

    // Les mois n'ont pas bougé : le droit se sert avant, il ne remplace rien.
    let solde = ventilation::solde(&con, membre, exercice).unwrap().unwrap();
    assert_eq!((solde.du, solde.paye, solde.reste), (18_000, 0, 18_000));
}

// ------------------------------------------------------------------
//  17. Anticipation : le versement couvre les mois à venir.
// ------------------------------------------------------------------
#[test]
fn un_versement_anticipe_l_annee_suivante() {
    let b = base();
    let mut con = ouvrir(&b);
    let exercice = id_exercice(&con, "2026-01-01").expect("exercice 2026 migré");
    let membre = creer_membre(
        &con,
        premiere_famille(&con),
        "ZZANTICIPE",
        Some("2026-12-01"),
        None,
    );

    // L'aperçu annonce la création et ne confond pas les mois de l'exercice
    // à venir avec le droit d'adhésion : leur échéance n'existe pas encore.
    let plan = ventilation::plan_ventilation(&con, membre, exercice, 10_000, jour(2026, 12, 5))
        .expect("plan");
    assert_eq!(plan.annees_a_creer, vec![2027]);
    assert!(
        plan.affectations.iter().all(|v| !v.adhesion),
        "un mois anticipé n'est pas un droit d'adhésion"
    );

    let paiement = ventilation::ventiler(
        &mut con,
        membre,
        exercice,
        10_000,
        jour(2026, 12, 5),
        "especes",
    )
    .expect("10 000 F : décembre puis janvier à septembre 2027");

    let mois: Vec<(i32, u32, i64)> = paiement
        .affectations
        .iter()
        .map(|v| (v.annee, v.mois, v.montant))
        .collect();
    assert_eq!(mois.len(), 10);
    assert_eq!(mois[0], (2026, 12, 1_000));
    assert_eq!(mois[1], (2027, 1, 1_000));
    assert_eq!(mois[9], (2027, 9, 1_000));
    assert!(
        id_exercice(&con, "2027-01-01").is_some(),
        "l'exercice 2027 est créé pour encaisser l'anticipation"
    );
}

/// Annuler le versement qui a ouvert l'exercice d'avance ne referme pas la
/// campagne : l'exercice orphelin est conservé, avec ses douze mois vides, et
/// accueille le versement suivant.
#[test]
fn annuler_l_anticipation_conserve_l_exercice_ouvert() {
    let b = base();
    let mut con = ouvrir(&b);
    let exercice = id_exercice(&con, "2026-01-01").expect("exercice 2026 migré");
    let membre = creer_membre(
        &con,
        premiere_famille(&con),
        "ZZORPHELIN",
        Some("2026-12-01"),
        None,
    );

    let paiement = ventilation::ventiler(
        &mut con,
        membre,
        exercice,
        10_000,
        jour(2026, 12, 5),
        "especes",
    )
    .expect("décembre puis 2027");
    let anticipe = id_exercice(&con, "2027-01-01").expect("exercice 2027 créé");

    ventilation::supprimer_paiement(&mut con, paiement.id).expect("annulation");

    assert_eq!(
        id_exercice(&con, "2027-01-01"),
        Some(anticipe),
        "l'exercice ouvert par l'anticipation reste en place"
    );
    let echeances: i64 = con
        .query_row(
            "SELECT COUNT(*) FROM echeances WHERE exercice_id = ?1",
            params![anticipe],
            |l| l.get(0),
        )
        .unwrap();
    assert_eq!(echeances, 12, "ses douze mois restent disponibles");
    let paiements: i64 = con
        .query_row(
            "SELECT COUNT(*) FROM paiements WHERE membre_id = ?1",
            params![membre],
            |l| l.get(0),
        )
        .unwrap();
    assert_eq!(paiements, 0, "le versement, lui, a bien disparu");

    // L'exercice conservé n'est pas une coquille vide : le versement suivant y
    // entre normalement, dès janvier 2027.
    let suivant = ventilation::ventiler(
        &mut con,
        membre,
        anticipe,
        1_000,
        jour(2026, 12, 6),
        "especes",
    )
    .expect("versement sur l'exercice conservé");
    assert_eq!(suivant.affectations.len(), 1);
    assert_eq!(suivant.affectations[0].annee, 2027);
    assert_eq!(suivant.affectations[0].mois, 1);
}

#[test]
fn un_versement_au_dela_du_du_connu_est_refuse_sans_creer_d_exercice() {
    let b = base();
    let mut con = ouvrir(&b);
    let exercice = id_exercice(&con, "2026-01-01").expect("exercice 2026 migré");
    let membre = creer_membre(
        &con,
        premiere_famille(&con),
        "ZZTROP",
        Some("2026-12-01"),
        None,
    );

    match ventilation::ventiler(
        &mut con,
        membre,
        exercice,
        30_000,
        jour(2026, 12, 5),
        "especes",
    ) {
        Err(Erreur::Reliquat(total, reste)) => {
            assert_eq!((total, reste), (30_000, 17_000), "13 000 F connus");
        }
        autre => panic!("attendu Reliquat, obtenu {autre:?}"),
    }

    assert!(
        id_exercice(&con, "2027-01-01").is_none(),
        "un versement refusé ne crée aucun exercice"
    );
    let paiements: i64 = con
        .query_row(
            "SELECT COUNT(*) FROM paiements WHERE membre_id = ?1",
            params![membre],
            |l| l.get(0),
        )
        .unwrap();
    assert_eq!(paiements, 0, "aucune écriture");
}

// ------------------------------------------------------------------
//  18. L'historique n'est pas rattrapé : aucun droit, aucune alerte neuve.
// ------------------------------------------------------------------
#[test]
fn les_membres_de_l_historique_n_ont_pas_de_droit_d_adhesion() {
    let b = base();
    let con = ouvrir(&b);

    let version: i64 = con
        .query_row("PRAGMA user_version", [], |l| l.get(0))
        .unwrap();
    assert_eq!(
        version,
        db::VERSION_SCHEMA,
        "la copie v2 a été migrée en v3"
    );

    let droits: i64 = con
        .query_row("SELECT COUNT(*) FROM adhesions", [], |l| l.get(0))
        .unwrap();
    assert_eq!(droits, 0, "aucun rattrapage pour les 599 membres");

    let total: i64 = con
        .query_row("SELECT SUM(montant) FROM affectations", [], |l| l.get(0))
        .unwrap();
    assert_eq!(total, 1_807_000, "l'historique est intact");

    let alertes = db::autodiagnostic(&con).expect("diagnostic");
    assert_eq!(alertes.len(), 1, "alertes inattendues : {alertes:?}");
    assert!(alertes[0].contains("au-delà du dû"));
}

// ------------------------------------------------------------------
//  19. Cas limites des règles d'argent : année charnière, sortie,
//      trou d'exercice, montant juste.
// ------------------------------------------------------------------

/// Inscription au milieu de décembre : le mois d'adhésion compte entier, donc
/// les six mois majorés vont de décembre à mai et changent d'année au passage.
/// L'exercice 2027 est créé au tarif de 1 000 F, mais ce membre y paie 2 000 F
/// jusqu'en mai : c'est le tarif de sa fiche qui décide, pas celui du fichier.
#[test]
fn une_inscription_de_decembre_paie_le_tarif_majore_jusqu_en_mai() {
    let b = base();
    let mut con = ouvrir(&b);
    let exercice = id_exercice(&con, "2026-01-01").expect("exercice 2026 migré");
    let fiche = fiche_inscrite(premiere_famille(&con), "ZZCHAR", "2026-12-15");
    let membre = membres::enregistrer(&mut con, &fiche).expect("inscription");

    let paiement = ventilation::ventiler(
        &mut con,
        membre,
        exercice,
        10_000,
        jour(2026, 12, 20),
        "especes",
    )
    .expect("droit, décembre puis 2027");
    let lignes: Vec<(i32, u32, i64, bool)> = paiement
        .affectations
        .iter()
        .map(|v| (v.annee, v.mois, v.montant, v.adhesion))
        .collect();
    assert_eq!(
        lignes,
        vec![
            (2026, 0, 2_000, true),
            (2026, 12, 2_000, false),
            (2027, 1, 2_000, false),
            (2027, 2, 2_000, false),
            (2027, 3, 2_000, false),
        ],
        "le droit d'abord, puis le mois d'adhésion au tarif majoré"
    );

    let anticipe = id_exercice(&con, "2027-01-01").expect("exercice 2027 ouvert");
    let suivant = ventilation::ventiler(
        &mut con,
        membre,
        anticipe,
        5_000,
        jour(2026, 12, 21),
        "especes",
    )
    .expect("avril, mai puis juin");
    let mois: Vec<(i32, u32, i64)> = suivant
        .affectations
        .iter()
        .map(|v| (v.annee, v.mois, v.montant))
        .collect();
    assert_eq!(
        mois,
        vec![(2027, 4, 2_000), (2027, 5, 2_000), (2027, 6, 1_000)],
        "six mois majorés : décembre à mai ; juin revient au tarif normal"
    );
}

/// Un membre sorti en juin n'est plus cotisant en 2027 : le surplus d'un
/// versement ne doit pas partir en anticipation, il est refusé.
#[test]
fn un_membre_sorti_ne_paie_rien_apres_sa_sortie() {
    let b = base();
    let mut con = ouvrir(&b);
    let exercice = id_exercice(&con, "2026-01-01").expect("exercice 2026 migré");
    let membre = creer_membre(
        &con,
        premiere_famille(&con),
        "ZZPARTI",
        Some("2026-01-01"),
        Some("2026-06-15"),
    );

    // Janvier à juin : six mois dus, 6 000 F. Les 4 000 F restants n'ont plus
    // d'échéance, ni en 2026 ni en 2027.
    match ventilation::ventiler(
        &mut con,
        membre,
        exercice,
        10_000,
        jour(2026, 10, 1),
        "especes",
    ) {
        Err(Erreur::Reliquat(total, reste)) => assert_eq!((total, reste), (10_000, 4_000)),
        autre => panic!("attendu Reliquat, obtenu {autre:?}"),
    }

    assert!(
        id_exercice(&con, "2027-01-01").is_none(),
        "un sortant ne fait ouvrir aucun exercice"
    );
    let paiements: i64 = con
        .query_row(
            "SELECT COUNT(*) FROM paiements WHERE membre_id = ?1",
            params![membre],
            |l| l.get(0),
        )
        .unwrap();
    assert_eq!(paiements, 0, "aucune écriture");
}

/// Sorti avant l'exercice choisi : aucune échéance ne le concerne, et rien ne
/// s'écrit (pas même un exercice).
#[test]
fn un_membre_sorti_avant_l_exercice_n_a_aucune_echeance() {
    let b = base();
    let mut con = ouvrir(&b);
    let exercice = id_exercice(&con, "2026-01-01").expect("exercice 2026 migré");
    let membre = creer_membre(
        &con,
        premiere_famille(&con),
        "ZZSORTI",
        Some("2025-01-01"),
        Some("2025-12-31"),
    );

    assert!(matches!(
        ventilation::ventiler(
            &mut con,
            membre,
            exercice,
            1_000,
            jour(2026, 2, 1),
            "especes"
        ),
        Err(Erreur::AucuneEcheance)
    ));
    assert!(id_exercice(&con, "2027-01-01").is_none(), "aucun exercice");
}

/// Exercices non contigus : si 2027 manque, la cascade saute l'année absente
/// au lieu de l'inventer, et l'anticipation part après le dernier exercice.
#[test]
fn un_trou_d_exercice_n_invente_pas_l_annee_manquante() {
    let b = base();
    let con = ouvrir(&b);
    let exercice = id_exercice(&con, "2026-01-01").expect("exercice 2026 migré");
    creer_exercice(
        &con,
        "Campagne 2028",
        jour(2028, 1, 1),
        jour(2028, 12, 31),
        1_000,
    )
    .expect("exercice 2028 ajouté");
    let membre = creer_membre(
        &con,
        premiere_famille(&con),
        "ZZTROU",
        Some("2026-01-01"),
        None,
    );

    // 2026 + 2028 : vingt-quatre mois dus, 24 000 F. Rien à anticiper.
    let plan = ventilation::plan_ventilation(&con, membre, exercice, 24_000, jour(2026, 2, 1))
        .expect("plan");
    assert_eq!(plan.reliquat, 0);
    assert!(
        plan.annees_a_creer.is_empty(),
        "2027 n'existe pas : rien à ouvrir, la cascade saute le trou"
    );
    assert_eq!(plan.affectations.len(), 24);
    assert_eq!(
        (plan.affectations[12].annee, plan.affectations[12].mois),
        (2028, 1),
        "après décembre 2026 vient janvier 2028, sans 2027 entre les deux"
    );
    assert_eq!(
        (plan.affectations[23].annee, plan.affectations[23].mois),
        (2028, 12)
    );
}

/// Le montant juste tombe pile : aucun exercice ouvert. Un franc de plus part
/// en anticipation d'un an, au lieu d'être refusé.
#[test]
fn le_montant_exact_du_du_n_ouvre_aucun_exercice() {
    let b = base();
    let con = ouvrir(&b);
    let exercice = id_exercice(&con, "2026-01-01").expect("exercice 2026 migré");
    let membre = creer_membre(
        &con,
        premiere_famille(&con),
        "ZZJUSTE",
        Some("2026-01-01"),
        None,
    );

    let juste = ventilation::plan_ventilation(&con, membre, exercice, 12_000, jour(2026, 1, 2))
        .expect("plan");
    assert_eq!((juste.ventile, juste.reliquat), (12_000, 0));
    assert_eq!(juste.affectations.len(), 12);
    assert!(
        juste.annees_a_creer.is_empty(),
        "le compte est juste : pas d'anticipation"
    );

    let surplus = ventilation::plan_ventilation(&con, membre, exercice, 12_001, jour(2026, 1, 2))
        .expect("plan");
    assert_eq!((surplus.ventile, surplus.reliquat), (12_001, 0));
    assert_eq!(
        surplus.annees_a_creer,
        vec![2027],
        "un franc de trop ouvre l'année suivante, il n'est pas refusé"
    );
}
