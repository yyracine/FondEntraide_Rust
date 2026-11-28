//! Coquille Tauri : aucune règle métier ici, seulement l'ouverture de la base
//! et des commandes qui délèguent au crate `fonds-core`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use fonds_core::rusqlite::Connection;
use fonds_core::{
    db, demo, domaine, exercices, hierarchie, membres, noeuds, purge, sauvegardes, tarifs,
    ventilation,
};

/// État partagé : une connexion, ou l'erreur qui empêche de l'ouvrir (affichée
/// dans l'interface plutôt que de faire tomber la fenêtre).
struct Etat {
    base: Result<Mutex<Connection>, String>,
    /// Vrai quand la fenêtre tourne sur la base de démonstration.
    demo: bool,
    /// Chemin de la base ouverte. En démonstration, c'est le fichier
    /// temporaire : sauvegardes et exports restent donc à côté de lui, jamais
    /// dans le dossier des vraies données.
    chemin: PathBuf,
}

impl Etat {
    fn ouvrir() -> Self {
        // `fonds-app --demo` : une base fictive, jamais celle de l'utilisateur.
        if std::env::args().any(|argument| argument == "--demo") {
            let (chemin, neuve) = chemin_demo();
            let base = match if neuve {
                demo::creer(&chemin)
            } else {
                // Une démonstration tourne déjà : son fichier est verrouillé,
                // on la rejoint au lieu d'échouer sur un schéma existant.
                db::ouvrir(&chemin)
            } {
                Ok(con) => Ok(Mutex::new(con)),
                Err(erreur) => Err(format!("base de démonstration impossible : {erreur}")),
            };
            return Etat {
                base,
                demo: true,
                chemin,
            };
        }

        match chemin_base() {
            Some(chemin) => {
                let base = match db::ouvrir(&chemin) {
                    Ok(con) => Ok(Mutex::new(con)),
                    Err(erreur) => Err(format!(
                        "Base introuvable ou illisible : {} — {erreur}",
                        chemin.display()
                    )),
                };
                Etat {
                    base,
                    demo: false,
                    chemin,
                }
            }
            // Aucun fichier : on n'ouvre rien. SQLite créerait une base vide,
            // puis refuserait le schéma 0 par un message incompréhensible.
            None => Etat {
                base: Err(base_absente()),
                demo: false,
                chemin: emplacements_utilisateur()
                    .into_iter()
                    .next()
                    .unwrap_or_else(|| PathBuf::from(NOM_BASE)),
            },
        }
    }

    fn avec<T>(
        &self,
        requete: impl FnOnce(&Connection) -> Result<T, fonds_core::Erreur>,
    ) -> Result<T, String> {
        let verrou = self.base.as_ref().map_err(|e| e.clone())?;
        let con = verrou
            .lock()
            .map_err(|_| "verrou de base empoisonné".to_string())?;
        requete(&con).map_err(|e| e.to_string())
    }
}

/// Base de démonstration : un fichier temporaire, recréé à chaque lancement
/// pour que les essais ne s'accumulent pas et ne touchent jamais la vraie base.
fn chemin_demo() -> (PathBuf, bool) {
    let chemin = std::env::temp_dir().join("fonds-entraide-demo.db");
    for suffixe in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{suffixe}", chemin.display()));
    }
    // Vrai si le fichier a bien disparu : une démo déjà ouverte le verrouille,
    // et on la réutilise au lieu de repartir de zéro.
    let neuve = !chemin.exists();
    (chemin, neuve)
}

/// Nom du fichier de base ouvert par l'application.
const NOM_BASE: &str = "cotisations_v2.db";

/// Dossier de données de l'utilisateur : `%APPDATA%\bj.fonds.entraide`, le
/// même que `app_data_dir` de Tauri (identifiant de `tauri.conf.json`). Il ne
/// dépend ni du poste de compilation ni du dossier d'installation : après une
/// réinstallation, la base y est retrouvée.
fn dossier_donnees() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|appdata| PathBuf::from(appdata).join("bj.fonds.entraide"))
}

/// Emplacements visibles par l'utilisateur, dans l'ordre de préférence :
/// 1. à côté de l'exécutable (installation portable, copie par clé USB) ;
/// 2. le dossier de données de l'utilisateur.
fn emplacements_utilisateur() -> Vec<PathBuf> {
    let mut emplacements = Vec::new();

    if let Some(dossier) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        emplacements.push(dossier.join(NOM_BASE));
    }

    if let Some(dossier) = dossier_donnees() {
        emplacements.push(dossier.join(NOM_BASE));
    }

    emplacements
}

/// Tous les emplacements essayés. La racine du dépôt ne sert qu'au binaire
/// lancé depuis les sources (`cargo run`, `target/release/fonds-app.exe`) :
/// sur un autre poste elle ne désigne rien, et le message d'absence ne la
/// montre donc jamais.
fn emplacements_essayes() -> Vec<PathBuf> {
    let mut emplacements = emplacements_utilisateur();
    if let Some(racine) = Path::new(env!("CARGO_MANIFEST_DIR")).parent() {
        emplacements.push(racine.join(NOM_BASE));
    }
    emplacements
}

/// Premier emplacement qui désigne un fichier réellement présent.
fn premier_fichier(emplacements: Vec<PathBuf>) -> Option<PathBuf> {
    emplacements.into_iter().find(|candidat| candidat.is_file())
}

/// Ordre de recherche de la base :
/// 1. variable d'environnement `FONDS_DB` (tests, base partagée) ;
/// 2. le premier emplacement existant de `emplacements_essayes`.
///
/// `None` quand aucun fichier n'est présent : l'application ne doit pas en
/// créer un vide au passage.
fn chemin_base() -> Option<PathBuf> {
    if let Some(chemin) = std::env::var_os("FONDS_DB") {
        return Some(PathBuf::from(chemin));
    }

    premier_fichier(emplacements_essayes())
}

/// Message d'absence : il nomme les emplacements exacts où déposer le fichier,
/// au lieu de laisser l'utilisateur deviner après un changement de poste.
fn base_absente() -> String {
    let emplacements: Vec<String> = emplacements_utilisateur()
        .iter()
        .map(|candidat| format!("« {} »", candidat.display()))
        .collect();
    if emplacements.is_empty() {
        return format!(
            "Base introuvable : le fichier {NOM_BASE} est absent du dossier de l'application."
        );
    }
    format!(
        "Base introuvable : copiez le fichier {NOM_BASE} dans {} puis relancez l'application.",
        emplacements.join(" ou dans ")
    )
}

#[tauri::command]
fn resume(etat: tauri::State<Etat>) -> Result<hierarchie::Resume, String> {
    etat.avec(hierarchie::resume)
}

#[tauri::command]
fn clans(etat: tauri::State<Etat>) -> Result<Vec<hierarchie::Clan>, String> {
    etat.avec(hierarchie::clans)
}

#[tauri::command]
fn grandes_familles(
    etat: tauri::State<Etat>,
    clan_id: i64,
) -> Result<Vec<hierarchie::GrandeFamille>, String> {
    etat.avec(|con| hierarchie::grandes_familles(con, clan_id))
}

#[tauri::command]
fn lignees(
    etat: tauri::State<Etat>,
    grande_famille_id: i64,
) -> Result<Vec<hierarchie::Lignee>, String> {
    etat.avec(|con| hierarchie::lignees(con, grande_famille_id))
}

#[tauri::command]
fn familles(etat: tauri::State<Etat>, lignee_id: i64) -> Result<Vec<hierarchie::Famille>, String> {
    etat.avec(|con| hierarchie::familles(con, lignee_id))
}

#[tauri::command]
fn exercices(etat: tauri::State<Etat>) -> Result<Vec<hierarchie::Exercice>, String> {
    etat.avec(hierarchie::exercices)
}

/// Exercice qui suivrait le dernier enregistré : l'interface l'annonce avant
/// de le créer. Lecture seule.
#[tauri::command]
fn prochain_exercice(
    etat: tauri::State<Etat>,
) -> Result<Option<exercices::ProchainExercice>, String> {
    etat.avec(exercices::prochain)
}

/// Ouvre l'exercice suivant (même tarif), avec ses douze échéances.
#[tauri::command]
fn ouvrir_exercice_suivant(
    etat: tauri::State<Etat>,
) -> Result<exercices::ProchainExercice, String> {
    let verrou = etat.base.as_ref().map_err(|e| e.clone())?;
    let con = verrou
        .lock()
        .map_err(|_| "verrou de base empoisonné".to_string())?;
    exercices::creer_suivant(&con).map_err(|e| e.to_string())
}

/// Enregistre un versement : la ventilation, le numéro de reçu et le contrôle
/// d'incohérence sont faits par `ventilation::ventiler_iso`, dans une seule
/// transaction. Ici, on ne fait que tenir le verrou d'écriture.
#[tauri::command]
fn enregistrer_paiement(
    etat: tauri::State<Etat>,
    membre_id: i64,
    exercice_id: i64,
    montant: i64,
    date_paiement: String,
    mode: String,
) -> Result<domaine::Paiement, String> {
    let verrou = etat.base.as_ref().map_err(|e| e.clone())?;
    let mut con = verrou
        .lock()
        .map_err(|_| "verrou de base empoisonné".to_string())?;
    ventilation::ventiler_iso(
        &mut con,
        membre_id,
        exercice_id,
        montant,
        &date_paiement,
        &mode,
    )
    .map_err(|e| e.to_string())
}

/// Répartition prévisionnelle : quels mois, quelles années, et quelle part
/// resterait sans imputation. Lecture seule, appelée à chaque frappe.
#[tauri::command]
fn previsualiser(
    etat: tauri::State<Etat>,
    membre_id: i64,
    exercice_id: i64,
    montant: i64,
    date_paiement: String,
) -> Result<domaine::PlanVentilation, String> {
    etat.avec(|con| {
        ventilation::plan_ventilation_iso(con, membre_id, exercice_id, montant, &date_paiement)
    })
}

/// Recherche par nom ou prénom dans toute la base : encaisser ne doit pas
/// obliger à descendre clan → grande famille → lignée → famille.
#[tauri::command]
fn rechercher_membres(
    etat: tauri::State<Etat>,
    recherche: String,
    exercice_id: Option<i64>,
) -> Result<Vec<hierarchie::MembreTrouve>, String> {
    etat.avec(|con| {
        hierarchie::rechercher_membres(con, None, Some(recherche.as_str()), exercice_id, None, 25)
    })
}

/// Liste complète des membres, toutes familles confondues : sert à l'export
/// global, qui ne doit pas dépendre de la famille affichée.
#[tauri::command]
fn tous_membres(
    etat: tauri::State<Etat>,
    exercice_id: Option<i64>,
) -> Result<Vec<hierarchie::MembreTrouve>, String> {
    etat.avec(|con| hierarchie::tous_membres(con, exercice_id))
}

/// Fiche du membre : tous ses versements, reçu et mois couverts compris.
#[tauri::command]
fn paiements_membre(
    etat: tauri::State<Etat>,
    membre_id: i64,
) -> Result<Vec<domaine::PaiementHistorique>, String> {
    etat.avec(|con| ventilation::historique_paiements(con, membre_id))
}

/// Annule un versement : les mois redeviennent dus, le numéro de reçu reste
/// consommé (D9).
#[tauri::command]
fn supprimer_paiement(etat: tauri::State<Etat>, paiement_id: i64) -> Result<(), String> {
    let verrou = etat.base.as_ref().map_err(|e| e.clone())?;
    let mut con = verrou
        .lock()
        .map_err(|_| "verrou de base empoisonné".to_string())?;
    ventilation::supprimer_paiement(&mut con, paiement_id).map_err(|e| e.to_string())
}

/// Soldes d'un membre précis, pour rafraîchir la feuille après un versement
/// même quand le membre a été trouvé par la recherche.
#[tauri::command]
fn membre(
    etat: tauri::State<Etat>,
    membre_id: i64,
    exercice_id: Option<i64>,
) -> Result<Option<hierarchie::MembreResume>, String> {
    etat.avec(|con| hierarchie::membre(con, membre_id, exercice_id, None))
}

#[tauri::command]
fn membres(
    etat: tauri::State<Etat>,
    famille_id: i64,
    recherche: Option<String>,
    exercice_id: Option<i64>,
    date_reference: Option<String>,
) -> Result<Vec<hierarchie::MembreResume>, String> {
    etat.avec(|con| {
        hierarchie::membres(
            con,
            famille_id,
            recherche.as_deref(),
            exercice_id,
            date_reference.as_deref(),
        )
    })
}

/// Grille des douze mois d'un membre sur un exercice : ce que la fiche affiche
/// sous les soldes, mois par mois.
#[tauri::command]
fn grille_membre(
    etat: tauri::State<Etat>,
    membre_id: i64,
    exercice_id: i64,
    date_reference: String,
) -> Result<Vec<domaine::MoisMembre>, String> {
    etat.avec(|con| ventilation::grille_membre(con, membre_id, exercice_id, &date_reference))
}

/// Écriture des membres : le formulaire envoie la fiche complète, le cœur
/// vérifie (nom, statut, parent de la même famille, anti-cycle) et renvoie
/// une erreur lisible plutôt qu'une contrainte SQLite.
#[tauri::command]
fn membre_edition(
    etat: tauri::State<Etat>,
    membre_id: i64,
) -> Result<membres::FicheMembre, String> {
    etat.avec(|con| membres::edition(con, membre_id))
}

#[tauri::command]
fn parents_candidats(
    etat: tauri::State<Etat>,
    famille_id: i64,
    exclure: Option<i64>,
) -> Result<Vec<membres::CandidatParent>, String> {
    etat.avec(|con| membres::candidats_parent(con, famille_id, exclure))
}

#[tauri::command]
fn enregistrer_membre(
    etat: tauri::State<Etat>,
    fiche: membres::FicheMembre,
) -> Result<i64, String> {
    let verrou = etat.base.as_ref().map_err(|e| e.clone())?;
    let mut con = verrou
        .lock()
        .map_err(|_| "verrou de base empoisonné".to_string())?;
    membres::enregistrer(&mut con, &fiche).map_err(|e| e.to_string())
}

#[tauri::command]
fn supprimer_membre(etat: tauri::State<Etat>, membre_id: i64) -> Result<(), String> {
    let verrou = etat.base.as_ref().map_err(|e| e.clone())?;
    let mut con = verrou
        .lock()
        .map_err(|_| "verrou de base empoisonné".to_string())?;
    membres::supprimer(&mut con, membre_id).map_err(|e| e.to_string())
}

/// Écriture de la hiérarchie : créer, renommer, supprimer un clan, une grande
/// famille, une lignée ou une famille. Le niveau voyage en clair (`clan`,
/// `grande_famille`, `lignee`, `famille`) et n'est jamais interprété en SQL.
#[tauri::command]
fn creer_noeud(
    etat: tauri::State<Etat>,
    niveau: noeuds::Niveau,
    parent_id: Option<i64>,
    nom: String,
) -> Result<i64, String> {
    let verrou = etat.base.as_ref().map_err(|e| e.clone())?;
    let mut con = verrou
        .lock()
        .map_err(|_| "verrou de base empoisonné".to_string())?;
    noeuds::creer(&mut con, niveau, parent_id, &nom).map_err(|e| e.to_string())
}

#[tauri::command]
fn renommer_noeud(
    etat: tauri::State<Etat>,
    niveau: noeuds::Niveau,
    id: i64,
    nom: String,
) -> Result<(), String> {
    let verrou = etat.base.as_ref().map_err(|e| e.clone())?;
    let mut con = verrou
        .lock()
        .map_err(|_| "verrou de base empoisonné".to_string())?;
    noeuds::renommer(&mut con, niveau, id, &nom).map_err(|e| e.to_string())
}

#[tauri::command]
fn supprimer_noeud(
    etat: tauri::State<Etat>,
    niveau: noeuds::Niveau,
    id: i64,
) -> Result<(), String> {
    let verrou = etat.base.as_ref().map_err(|e| e.clone())?;
    let mut con = verrou
        .lock()
        .map_err(|_| "verrou de base empoisonné".to_string())?;
    noeuds::supprimer(&mut con, niveau, id).map_err(|e| e.to_string())
}

/// Change le tarif mensuel d'un exercice à partir d'un mois donné. Les mois
/// antérieurs gardent leur montant, même impayés.
#[tauri::command]
fn changer_tarif(
    etat: tauri::State<Etat>,
    exercice_id: i64,
    montant: i64,
    date_effet: String,
) -> Result<tarifs::TarifChange, String> {
    let verrou = etat.base.as_ref().map_err(|e| e.clone())?;
    let mut con = verrou
        .lock()
        .map_err(|_| "verrou de base empoisonné".to_string())?;
    tarifs::changer(&mut con, exercice_id, montant, &date_effet).map_err(|e| e.to_string())
}

/// Liste les copies de la base, de la plus récente à la plus ancienne.
#[tauri::command]
fn sauvegardes(etat: tauri::State<Etat>) -> Result<Vec<sauvegardes::Sauvegarde>, String> {
    let base = etat.chemin.clone();
    etat.avec(|_| sauvegardes::lister(&base))
}

/// Crée une copie de la base, puis ne garde que les plus récentes.
#[tauri::command]
fn sauvegarder_base(etat: tauri::State<Etat>) -> Result<sauvegardes::Sauvegarde, String> {
    let base = etat.chemin.clone();
    let copie = etat.avec(|con| sauvegardes::sauvegarder(con, &base))?;
    // Le nettoyage ne doit pas faire échouer une copie déjà écrite et vérifiée.
    let _ = sauvegardes::purger(&base);
    Ok(copie)
}

/// Restaure une copie. Le nom vient de l'interface : le cœur refuse toute
/// traversée de chemin. La base courante est sauvegardée avant l'écriture.
#[tauri::command]
fn restaurer_base(
    etat: tauri::State<Etat>,
    nom: String,
) -> Result<sauvegardes::Sauvegarde, String> {
    let base = etat.chemin.clone();
    let chemin = sauvegardes::chemin_de(&base, &nom).map_err(|e| e.to_string())?;
    let verrou = etat.base.as_ref().map_err(|e| e.clone())?;
    let mut con = verrou
        .lock()
        .map_err(|_| "verrou de base empoisonné".to_string())?;
    sauvegardes::restaurer(&mut con, &chemin, &base).map_err(|e| e.to_string())
}

/// Purge la base après une copie de sécurité automatique. La portée vient de
/// l'interface et le cœur la valide : une faute de frappe ne vide rien. Les
/// compteurs de reçus déjà consommés restent en place (D4).
#[tauri::command]
fn purger_base(etat: tauri::State<Etat>, portee: String) -> Result<purge::Purge, String> {
    let portee = purge::Portee::depuis(&portee).map_err(|e| e.to_string())?;
    let base = etat.chemin.clone();
    let faite = etat.avec(|con| purge::purger_apres_copie(con, &base, portee))?;
    // Le nettoyage des copies ne doit pas faire échouer une purge déjà faite.
    let _ = sauvegardes::purger(&base);
    Ok(faite)
}

/// Écrit une liste affichée en CSV dans `exports`, à côté de la base.
/// La date du nom vient de SQLite, comme pour les sauvegardes.
#[tauri::command]
fn exporter_csv(
    etat: tauri::State<Etat>,
    nom: String,
    colonnes: Vec<String>,
    lignes: Vec<Vec<String>>,
) -> Result<fonds_core::exports::Export, String> {
    etat.avec(|con| {
        let instant: String = con.query_row(
            "SELECT strftime('%Y-%m-%d_%H-%M-%S', 'now', 'localtime')",
            [],
            |l| l.get(0),
        )?;
        fonds_core::exports::ecrire(&etat.chemin, &nom, &colonnes, &lignes, &instant)
    })
}

/// Ouvre une seconde fenêtre sur la base de démonstration. La fenêtre courante
/// garde la vraie base ouverte : aucune donnée réelle n'est touchée, et l'essai
/// se ferme d'un simple clic sur la croix.
#[tauri::command]
fn lancer_demo() -> Result<(), String> {
    let executable =
        std::env::current_exe().map_err(|erreur| format!("exécutable introuvable : {erreur}"))?;
    std::process::Command::new(executable)
        .arg("--demo")
        .spawn()
        .map_err(|erreur| format!("lancement impossible : {erreur}"))?;
    Ok(())
}

/// Vrai quand la fenêtre tourne sur la base de démonstration : l'interface
/// l'annonce, pour qu'aucune capture d'écran ne fasse passer la démo pour les
/// vraies données.
#[tauri::command]
fn mode_demo(etat: tauri::State<Etat>) -> bool {
    etat.demo
}

/// Contenu des deux documents d'aide, compilés dans le binaire. L'interface
/// les affiche dans une iframe : pas de seconde fenêtre ni de protocole
/// d'assets à charger, et l'aide reste disponible hors ligne.
fn contenu_aide(doc: &str) -> Result<&'static str, String> {
    match doc {
        "aide-memoire" => Ok(include_str!("../../aide-memoire.html")),
        "guide" => Ok(include_str!("../../ui/aide/guide.html")),
        autre => Err(format!("document d'aide inconnu : {autre}")),
    }
}

#[tauri::command]
fn lire_aide(doc: String) -> Result<String, String> {
    contenu_aide(&doc).map(str::to_owned)
}

fn main() {
    let etat = Etat::ouvrir();

    tauri::Builder::default()
        .manage(etat)
        .invoke_handler(tauri::generate_handler![
            resume,
            exercices,
            prochain_exercice,
            ouvrir_exercice_suivant,
            enregistrer_paiement,
            previsualiser,
            rechercher_membres,
            tous_membres,
            membre,
            paiements_membre,
            supprimer_paiement,
            grille_membre,
            membre_edition,
            parents_candidats,
            enregistrer_membre,
            supprimer_membre,
            creer_noeud,
            renommer_noeud,
            supprimer_noeud,
            changer_tarif,
            exporter_csv,
            sauvegardes,
            sauvegarder_base,
            restaurer_base,
            purger_base,
            mode_demo,
            lancer_demo,
            lire_aide,
            clans,
            grandes_familles,
            lignees,
            familles,
            membres
        ])
        .run(tauri::generate_context!())
        .expect("échec du lancement de Tauri");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_documents_d_aide_sont_embarques() {
        assert!(contenu_aide("aide-memoire")
            .unwrap()
            .contains("Fonds d'Entraide"));
        assert!(contenu_aide("guide").unwrap().contains("Guide du caissier"));
        assert!(contenu_aide("inconnu").is_err());
    }

    /// L'aide-mémoire A4 part dans le binaire tel quel : rien ne le régénère
    /// (contrairement au guide), donc rien ne le voyait vieillir. Les montants
    /// et le message de refus sont relus dans le cœur au lieu d'être recopiés
    /// ici : changer le tarif ou reformuler le refus sans retoucher la feuille
    /// du caissier fait échouer ce test.
    #[test]
    fn l_aide_memoire_reste_au_niveau_du_coeur() {
        use fonds_core::adhesions::{DROIT_ADHESION, MENSUEL_MAJORE, MOIS_MAJORES};

        let feuille = contenu_aide("aide-memoire").expect("feuille embarquée");

        // Elle est imprimée : elle doit rester une page A4 autonome.
        assert!(feuille.contains("size: A4"), "page A4 attendue");

        for montant in [DROIT_ADHESION, MENSUEL_MAJORE] {
            assert!(
                feuille.contains(&format!("{} F", milliers(montant))),
                "les {montant} F du tarif d'adhésion ne sont plus sur la feuille"
            );
        }
        assert!(
            feuille.contains(&format!("{MOIS_MAJORES} premiers mois")),
            "la durée du tarif majoré a changé sans la feuille"
        );

        // Le refus d'un versement qui dépasse un exercice : la feuille en cite
        // la phrase, et cette phrase est bien celle du message du cœur.
        let refus = fonds_core::Erreur::Reliquat(5_000, 2_000).to_string();
        let motif = "ne trouvent pas de mensualité à régler";
        assert!(
            refus.contains(motif),
            "le message du cœur a été réécrit : {refus}"
        );
        assert!(
            feuille.contains(motif),
            "l'aide-mémoire cite un refus qui n'existe plus"
        );
        assert!(
            feuille.contains("un seul exercice"),
            "la limite d'anticipation n'est plus rappelée"
        );
    }

    /// Montant écrit comme sur les documents du caissier : « 2 000 », groupes
    /// de trois chiffres séparés par une espace ordinaire.
    fn milliers(montant: i64) -> String {
        let chiffres = montant.abs().to_string();
        let mut sortie = String::new();
        for (rang, chiffre) in chiffres.char_indices() {
            if rang > 0 && (chiffres.len() - rang).is_multiple_of(3) {
                sortie.push(' ');
            }
            sortie.push(chiffre);
        }
        sortie
    }

    #[test]
    fn un_chemin_absent_n_est_jamais_retenu() {
        let dossier = std::env::temp_dir().join("fonds-chemin-test");
        let _ = std::fs::remove_dir_all(&dossier);
        std::fs::create_dir_all(&dossier).expect("dossier de test");
        let base = dossier.join(NOM_BASE);

        assert_eq!(
            premier_fichier(vec![base.clone()]),
            None,
            "un fichier absent ne doit pas être ouvert : SQLite en créerait un vide"
        );

        std::fs::write(&base, b"").expect("fichier de test");
        assert_eq!(premier_fichier(vec![base.clone()]), Some(base.clone()));

        let _ = std::fs::remove_dir_all(&dossier);
    }

    #[test]
    fn le_message_d_absence_nomme_le_fichier_et_un_dossier() {
        let message = base_absente();
        assert!(
            message.contains(NOM_BASE),
            "nom du fichier attendu : {message}"
        );
        assert!(
            message.contains("copiez"),
            "message actionnable : {message}"
        );
    }

    #[test]
    fn le_dossier_de_donnees_suit_l_identifiant_de_l_application() {
        // Hors Windows, `%APPDATA%` est absent : la fonction ne propose rien.
        if let Some(dossier) = dossier_donnees() {
            assert!(
                dossier.ends_with("bj.fonds.entraide"),
                "dossier inattendu : {}",
                dossier.display()
            );
        }
    }

    /// Le script local et la CI lancent les mêmes vérifications, dans le même
    /// ordre : élargir clippy ou remplacer une suite d'un seul côté ne se
    /// voyait nulle part. Seules les toolchains choisies pour ce poste et
    /// `CARGO_TARGET_DIR` diffèrent, et sont ignorés ici.
    #[test]
    fn les_commandes_du_script_et_de_la_ci_coincident() {
        let racine = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("la coquille est dans `src-tauri/`");
        let lire = |chemin: &str| {
            std::fs::read_to_string(racine.join(chemin))
                .unwrap_or_else(|e| panic!("{chemin} illisible : {e}"))
        };

        let script = commandes(&lire("scripts/verifier.sh"));
        let ci = commandes(&lire(".github/workflows/ci.yml"));
        assert_eq!(
            script, ci,
            "les commandes de scripts/verifier.sh et de .github/workflows/ci.yml \
             ont divergé"
        );
        assert_eq!(script.len(), 6, "six vérifications attendues : {script:?}");
    }

    /// Les commandes de vérification d'un fichier, dans l'ordre : celles de
    /// `scripts/verifier.sh`, écrites derrière `etape`/`etape_cargo`, et celles
    /// de `ci.yml`, derrière `run:` ou dans son bloc pwsh.
    fn commandes(texte: &str) -> Vec<String> {
        let mut lignes = Vec::new();
        let mut courante = String::new();
        for ligne in texte.split('\n') {
            let ligne = ligne.trim_end_matches('\r');
            match ligne.strip_suffix('\\') {
                Some(debut) => courante.push_str(debut),
                None => {
                    courante.push_str(ligne);
                    lignes.push(std::mem::take(&mut courante));
                }
            }
        }
        lignes.iter().filter_map(|ligne| commande(ligne)).collect()
    }

    /// Une ligne ramenée à la commande qu'elle lance, s'il s'en agit d'une.
    fn commande(ligne: &str) -> Option<String> {
        let mut ligne = ligne.trim();
        if ligne.starts_with('#') {
            return None;
        }
        // `etape fmt \` puis la commande : le nom de l'étape n'en fait pas
        // partie. Les clés YAML (`run:`, `- name:`) se retirent de même.
        for prefixe in ["etape_cargo ", "etape "] {
            if let Some(reste) = ligne.strip_prefix(prefixe) {
                ligne = reste.split_once(' ').map_or("", |(_, suite)| suite).trim();
            }
        }
        ligne = ligne.strip_prefix("- ").unwrap_or(ligne);
        if let Some(reste) = ligne.strip_prefix("run:") {
            ligne = reste.trim();
        }

        let mots: Vec<&str> = ligne
            .split_whitespace()
            .map(|mot| if mot == "\"$CARGO\"" { "cargo" } else { mot })
            .filter(|mot| !mot.contains("$TOOLCHAIN_"))
            .collect();
        let (premier, _) = mots.split_first()?;
        if !matches!(*premier, "cargo" | "node" | "python") {
            return None;
        }
        // Le reste d'une ligne shell (redirections, tubes) n'est pas la
        // commande : `cargo test -p fonds-core 2>&1 | Out-File …`.
        let commande: Vec<&str> = mots
            .into_iter()
            .take_while(|mot| !mot.contains(['|', '>', '<']))
            .collect();
        Some(commande.join(" "))
    }
}
