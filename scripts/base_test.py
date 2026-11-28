"""Fabrique la base de test anonymisée sur laquelle tournent les tests d'intégration.

    python scripts/base_test.py [source] [sortie]

La sortie par défaut est `core/tests/base_test.db`, versionnée avec le code :
`acceptation`, `hierarchie` et `purge` tournent dessus, sur GitHub Actions comme
sur un poste neuf, sans jamais approcher les données réelles des 599 membres.

La copie garde les **chiffres** que les tests figent — 7 clans, 46 grandes
familles, 391 familles, 599 membres, 227 versements, 1 805 affectations,
1 807 000 F — ainsi que les exercices, les échéances et les séquences de reçus.
Tout ce qui désignerait quelqu'un est en revanche brouillé, parce qu'un dépôt
public ne doit pas laisser deviner qui se cache derrière une ligne :

- le nominatif (noms, prénoms, téléphones, notes, noms de la hiérarchie,
  champs libres des versements) devient un simple rang ;
- les sexes et les ordres de fratrie sont redistribués entre les membres :
  mêmes valeurs, autres porteurs ;
- les dates d'entrée, de sortie et de statut sont décalées de quelques jours
  par membre, d'un décalage commun aux trois (la durée de présence survit) ;
- l'historique de paiements est réattribué : chaque versement passe à un autre
  membre, sans qu'aucun n'en reçoive deux, sa date glisse de quelques jours
  dans la même année et les numéros de reçu sont redistribués dans l'année.
  Les montants ne bougent pas, sans quoi le total de 1 807 000 F ne serait plus
  celui du Fonds.

Le script refuse d'écrire une copie qui s'écarte des chiffres de l'original
(nombre de lignes par table, total affecté), qui perd une valeur de sexe,
d'ordre de fratrie ou de reçu, qui laisse un membre à sa date d'entrée ou un
versement sur son membre d'origine, ou qui laisse passer un nom réel (recherche
de chaque valeur nominative dans le texte de la copie). La base réelle, elle,
n'est ouverte qu'en lecture : `sqlite3.Connection.backup` en fait un instantané
cohérent, journal WAL compris.

Régénérer la copie est une décision, pas une étape de compilation : le faire
quand l'historique a changé au point que les tests ne le décrivent plus, puis
versionner le fichier produit.

Le script sert aussi de garde : `python scripts/base_test.py --verifier` relit
`core/tests/base_test.db` en lecture seule et échoue si ses chiffres ont bougé
(7 clans, 391 familles, 599 membres, 227 versements, 1 807 000 F affectés) ou
si `user_version` n'est plus 3. La CI l'appelle avant les tests du cœur :
sans cette garde, une base tronquée ou remplacée en silence rendrait les 47
tests d'intégration trompeurs sans les faire échouer.
"""

import random
import sqlite3
import sys
from datetime import date, timedelta
from pathlib import Path

if hasattr(sys.stdout, "reconfigure"):
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")

RACINE = Path(__file__).resolve().parent.parent
SOURCE = RACINE / "cotisations_v2.db"
SORTIE = RACINE / "core" / "tests" / "base_test.db"

# Graine fixe : la copie est reproductible d'une régénération à l'autre.
GRAINE = 20261128

# Amplitude des décalages de dates, en jours. Assez pour qu'aucune date exacte
# ne survive, assez peu pour que l'historique reste vraisemblable.
DECALAGE_JOURS = 25

# Les chiffres que la base de test doit porter, et la version du schéma : les
# suites d'intégration y sont adossées, une base plus courte les rendrait
# vertes sans rien prouver.
ATTENDU = {
    "user_version": 3,
    "clans": 7,
    "familles": 391,
    "membres": 599,
    "paiements": 227,
}

# Total des affectations : ce que le Fonds a réellement encaissé.
TOTAL_ATTENDU = 1_807_000

# Ce qui doit rester identique d'une base à l'autre : la forme de l'historique.
# Les colonnes brouillées en sont absentes et sont vérifiées à part, dans
# `controler` : mêmes valeurs, autres porteurs.
FORME = {
    "clans": "id",
    "grandes_familles": "id, clan_id",
    "lignees": "id, grande_famille_id",
    "familles": "id, lignee_id, ordre",
    "membres": "id, famille_id, parent_id, statut",
    "adhesions": "membre_id, date_adhesion, droit, mensuel_majore, mois_majores",
    "exercices": "id, libelle, date_debut, date_fin, montant_mensuel, statut",
    "echeances": "id, exercice_id, annee, mois, date_echeance, montant_du",
    "paiements": "id, montant_total, mode",
    "affectations": "id, paiement_id, echeance_id, adhesion_id, montant",
    "sequences": "nom, annee, dernier",
    "meta": "cle, valeur",
}

# Niveaux de la hiérarchie : le nom est remplacé par son rang.
NIVEAUX = {
    "clans": "CLAN",
    "grandes_familles": "GRANDE FAMILLE",
    "lignees": "LIGNEE",
    "familles": "FAMILLE",
}

# Colonnes qui portent du nominatif et dont aucune valeur ne doit survivre.
NOMINATIF = {
    "clans": ("nom", "description"),
    "grandes_familles": ("nom", "description"),
    "lignees": ("nom", "description"),
    "familles": ("nom", "description"),
    "membres": ("nom", "prenom", "telephone", "notes"),
    "paiements": ("reference", "observation", "saisi_par"),
}


def permuter(con: sqlite3.Connection, table: str, colonne: str, where: str, hasard) -> None:
    """Échange les valeurs d'une colonne entre les lignes retenues."""
    lignes = con.execute(
        f"SELECT id, {colonne} FROM {table} WHERE {where} ORDER BY id"
    ).fetchall()
    valeurs = [valeur for _, valeur in lignes]
    hasard.shuffle(valeurs)
    con.executemany(
        f"UPDATE {table} SET {colonne} = ? WHERE id = ?",
        [(valeur, identifiant) for (identifiant, _), valeur in zip(lignes, valeurs)],
    )


def derangement(valeurs: list, hasard) -> list:
    """Une permutation sans point fixe : aucun versement ne garde son membre."""
    if len(valeurs) < 2:
        return list(valeurs)
    for _ in range(200):
        melange = list(valeurs)
        hasard.shuffle(melange)
        if all(avant != apres for avant, apres in zip(valeurs, melange)):
            return melange
    return valeurs[1:] + valeurs[:1]


def decaler(texte, jours: int, meme_annee: bool = False):
    """Décale une date ISO, en restant dans la même année quand c'est demandé."""
    if texte is None:
        return None
    origine = date.fromisoformat(texte)
    for sens in (1, -1):
        nouvelle = origine + timedelta(days=sens * jours)
        if not meme_annee or nouvelle.year == origine.year:
            return nouvelle.isoformat()
    return texte


def anonymiser(con: sqlite3.Connection) -> None:
    """Remplace le nominatif, en laissant tout le reste en place."""
    for table, prefixe in NIVEAUX.items():
        rangs = con.execute(f"SELECT id FROM {table} ORDER BY id").fetchall()
        chiffres = 3 if table == "familles" else 2
        for rang, (identifiant,) in enumerate(rangs, 1):
            con.execute(
                f"UPDATE {table} SET nom = ?, description = NULL WHERE id = ?",
                (f"{prefixe} {rang:0{chiffres}d}", identifiant),
            )

    membres = con.execute("SELECT id, prenom FROM membres ORDER BY id").fetchall()
    for rang, (identifiant, prenom) in enumerate(membres, 1):
        con.execute(
            "UPDATE membres SET nom = ?, prenom = ?, telephone = NULL, notes = NULL"
            " WHERE id = ?",
            (
                f"NOM {rang:03d}",
                # Un prénom absent le reste : la forme ne bouge pas.
                None if prenom is None else f"PRENOM {rang:03d}",
                identifiant,
            ),
        )

    con.execute(
        "UPDATE paiements SET reference = NULL, observation = NULL, saisi_par = NULL"
    )


def durcir(con: sqlite3.Connection) -> None:
    """Brouille les quasi-identifiants que le nominatif ne suffisait pas à cacher."""
    hasard = random.Random(GRAINE)

    # Sexes et ordres de fratrie : mêmes valeurs, autres porteurs. Un membre
    # n'est plus le seul à pouvoir être « celui qui entre en 2019 » ou « l'aîné
    # de trois ».
    permuter(con, "membres", "sexe", "1 = 1", hasard)
    permuter(con, "membres", "ordre_fratrie", "ordre_fratrie IS NOT NULL", hasard)

    # Dates du membre : un décalage propre à chacun, le même pour l'entrée, la
    # sortie et le changement de statut, afin que la durée de présence et la
    # cohérence avec le statut survivent.
    membres = con.execute(
        "SELECT id, date_entree, date_sortie, date_statut FROM membres ORDER BY id"
    ).fetchall()
    for identifiant, entree, sortie, statut in membres:
        if entree is None and sortie is None and statut is None:
            continue
        jours = hasard.randint(1, DECALAGE_JOURS) * hasard.choice((-1, 1))
        con.execute(
            "UPDATE membres SET date_entree = ?, date_sortie = ?, date_statut = ?"
            " WHERE id = ?",
            (decaler(entree, jours), decaler(sortie, jours), decaler(statut, jours), identifiant),
        )

    # Versements : réattribution à un autre membre (bijection, donc toujours un
    # versement par membre), date décalée dans la même année — les séquences de
    # reçus restent par année — et numéros de reçu redistribués, pour casser le
    # lien reçu ↔ montant ↔ date.
    paiements = con.execute(
        "SELECT id, membre_id, date_paiement FROM paiements ORDER BY id"
    ).fetchall()
    proprietaires = derangement([membre for _, membre, _ in paiements], hasard)
    for (identifiant, _, paiement), proprietaire in zip(paiements, proprietaires):
        con.execute(
            "UPDATE paiements SET membre_id = ?, date_paiement = ? WHERE id = ?",
            (
                proprietaire,
                decaler(paiement, hasard.randint(1, DECALAGE_JOURS), meme_annee=True),
                identifiant,
            ),
        )

    for (annee,) in con.execute(
        "SELECT DISTINCT substr(date_paiement, 1, 4) FROM paiements ORDER BY 1"
    ):
        lignes = con.execute(
            "SELECT id, numero_recu FROM paiements"
            " WHERE substr(date_paiement, 1, 4) = ? ORDER BY id",
            (annee,),
        ).fetchall()
        valeurs = [numero for _, numero in lignes]
        hasard.shuffle(valeurs)
        con.executemany(
            "UPDATE paiements SET numero_recu = ? WHERE id = ?",
            [(valeur, identifiant) for (identifiant, _), valeur in zip(lignes, valeurs)],
        )


def forme(con: sqlite3.Connection) -> dict:
    """La forme de la base, indépendante du nominatif."""
    return {
        table: con.execute(f"SELECT {colonnes} FROM {table} ORDER BY 1").fetchall()
        for table, colonnes in FORME.items()
    }


def valeurs(con: sqlite3.Connection, requete: str) -> list:
    """Une colonne, triée par sa représentation : None, entiers et textes mêlés."""
    return sorted((ligne[0] for ligne in con.execute(requete)), key=repr)


def nominatif(con: sqlite3.Connection) -> set:
    """Les valeurs nominatives de l'original, celles qui ne doivent pas survivre."""
    valeurs_ = set()
    for table, champs in NOMINATIF.items():
        for ligne in con.execute(f"SELECT {', '.join(champs)} FROM {table}"):
            for valeur in ligne:
                if isinstance(valeur, str) and len(valeur.strip()) >= 4:
                    valeurs_.add(valeur.strip())
    return valeurs_


def residus(con: sqlite3.Connection, valeurs_: set) -> list:
    """Les valeurs nominatives encore présentes dans le texte de la copie."""
    morceaux = []
    for (table,) in con.execute(
        "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name"
    ):
        colonnes = ", ".join(c[1] for c in con.execute(f"PRAGMA table_info({table})"))
        for ligne in con.execute(f"SELECT {colonnes} FROM {table}"):
            morceaux.extend(v for v in ligne if isinstance(v, str))
    texte = "\n".join(morceaux)
    return sorted(valeur for valeur in valeurs_ if valeur in texte)


def controler(source: sqlite3.Connection, copie: sqlite3.Connection) -> list:
    """Ce qui a bougé : les chiffres sont intacts, les porteurs ne le sont plus."""
    ecarts = []
    avant, apres = forme(source), forme(copie)
    for table in FORME:
        if avant[table] != apres[table]:
            ecarts.append(
                f"{table} : {len(avant[table])} ligne(s) dans l'original, "
                f"{len(apres[table])} dans la copie, ou contenu différent"
            )

    total = "SELECT SUM(montant) FROM affectations"
    if source.execute(total).fetchone() != copie.execute(total).fetchone():
        ecarts.append("total des affectations modifié")

    # Brouillage : mêmes valeurs, porteurs différents.
    for table, colonne in (
        ("membres", "sexe"),
        ("membres", "ordre_fratrie"),
        ("paiements", "numero_recu"),
    ):
        avant_valeurs = valeurs(source, f"SELECT {colonne} FROM {table}")
        apres_valeurs = valeurs(copie, f"SELECT {colonne} FROM {table}")
        if avant_valeurs != apres_valeurs:
            ecarts.append(f"{table}.{colonne} : valeurs de l'original non conservées")

    par_annee = (
        "SELECT substr(date_paiement, 1, 4), COUNT(*) FROM paiements GROUP BY 1 ORDER BY 1"
    )
    if list(source.execute(par_annee)) != list(copie.execute(par_annee)):
        ecarts.append("paiements : répartition des dates par année modifiée")

    avant_membres = dict(source.execute("SELECT id, membre_id FROM paiements"))
    apres_membres = dict(copie.execute("SELECT id, membre_id FROM paiements"))
    gardes = [
        identifiant
        for identifiant, membre in apres_membres.items()
        if avant_membres.get(identifiant) == membre
    ]
    if gardes:
        ecarts.append(f"{len(gardes)} versement(s) resté(s) sur son membre d'origine")

    for colonne in ("date_entree", "date_sortie", "date_statut"):
        avant_dates = dict(source.execute(f"SELECT id, {colonne} FROM membres"))
        apres_dates = dict(copie.execute(f"SELECT id, {colonne} FROM membres"))
        gardes = [
            identifiant
            for identifiant, valeur in apres_dates.items()
            if valeur is not None and avant_dates.get(identifiant) == valeur
        ]
        if gardes:
            ecarts.append(f"{len(gardes)} membre(s) garde(nt) sa {colonne} d'origine")

    integrite = copie.execute("PRAGMA integrity_check").fetchone()[0]
    if integrite != "ok":
        ecarts.append(f"intégrité de la copie : {integrite}")
    orphelines = copie.execute("PRAGMA foreign_key_check").fetchall()
    if orphelines:
        ecarts.append(f"{len(orphelines)} clé(s) étrangère(s) orpheline(s)")
    incoherents = copie.execute("SELECT COUNT(*) FROM v_paiements_incoherents").fetchone()[0]
    if incoherents:
        ecarts.append(f"{incoherents} paiement(s) incohérent(s)")

    restes = residus(copie, nominatif(source))
    if restes:
        ecarts.append(f"{len(restes)} valeur(s) nominative(s) encore présente(s)")
    return ecarts


def verifier(chemin: Path) -> list:
    """Les chiffres que la base de test doit porter, relus sans rien y écrire."""
    ecarts = []
    con = sqlite3.connect(f"{chemin.resolve().as_uri()}?mode=ro", uri=True)
    try:
        version = con.execute("PRAGMA user_version").fetchone()[0]
        if version != ATTENDU["user_version"]:
            ecarts.append(
                f"user_version {version} au lieu de {ATTENDU['user_version']}"
            )
        for table, nombre in ATTENDU.items():
            if table == "user_version":
                continue
            reel = con.execute(f"SELECT COUNT(*) FROM {table}").fetchone()[0]
            if reel != nombre:
                ecarts.append(f"{table} : {reel} ligne(s) au lieu de {nombre}")

        total = con.execute("SELECT SUM(montant) FROM affectations").fetchone()[0]
        if total != TOTAL_ATTENDU:
            ecarts.append(f"total affecté {total} F au lieu de {TOTAL_ATTENDU} F")

        integrite = con.execute("PRAGMA integrity_check").fetchone()[0]
        if integrite != "ok":
            ecarts.append(f"intégrité : {integrite}")
        orphelines = con.execute("PRAGMA foreign_key_check").fetchall()
        if orphelines:
            ecarts.append(f"{len(orphelines)} clé(s) étrangère(s) orpheline(s)")
    finally:
        con.close()
    return ecarts


def main(argv: list) -> int:
    if len(argv) > 1 and argv[1] in ("--verifier", "-v"):
        chemin = Path(argv[2]) if len(argv) > 2 else SORTIE
        if not chemin.is_file():
            print(f"{chemin} introuvable.", file=sys.stderr)
            return 1
        ecarts = verifier(chemin)
        if ecarts:
            print(
                f"{chemin} ne porte plus les chiffres attendus :", file=sys.stderr
            )
            for ecart in ecarts:
                print(f"  - {ecart}", file=sys.stderr)
            return 1
        print(
            f"Base de test conforme : {chemin} "
            f"(schéma v{ATTENDU['user_version']}, 7 clans, 391 familles, "
            f"599 membres, 227 versements, {TOTAL_ATTENDU} F affectés)"
        )
        return 0

    source = Path(argv[1]) if len(argv) > 1 else SOURCE
    sortie = Path(argv[2]) if len(argv) > 2 else SORTIE

    if not source.is_file():
        print(
            f"{source} introuvable : ce script part de la base réelle du Fonds, "
            "il ne peut pas la fabriquer.",
            file=sys.stderr,
        )
        return 1
    if source.resolve() == sortie.resolve():
        print("La copie ne peut pas écraser sa source.", file=sys.stderr)
        return 1

    if sortie.exists():
        sortie.unlink()

    # Lecture seule stricte : l'instantané ne doit rien écrire chez l'original,
    # pas même le point de reprise que SQLite effectue au dernier `close` d'une
    # base en mode WAL.
    reelle = sqlite3.connect(f"{source.resolve().as_uri()}?mode=ro", uri=True)
    try:
        copie = sqlite3.connect(sortie)
        try:
            # Instantané cohérent, journal WAL compris, sans écrire chez l'original.
            reelle.backup(copie)
            anonymiser(copie)
            durcir(copie)
            ecarts = controler(reelle, copie)
            if ecarts:
                print("Copie refusée :", file=sys.stderr)
                for ecart in ecarts:
                    print(f"  - {ecart}", file=sys.stderr)
                copie.close()
                sortie.unlink()
                return 1

            # VACUUM réécrit le fichier : aucune page libérée ne garde un nom.
            copie.commit()
            copie.execute("PRAGMA journal_mode = DELETE")
            copie.execute("VACUUM")
            copie.commit()
            resume = {
                table: copie.execute(f"SELECT COUNT(*) FROM {table}").fetchone()[0]
                for table in FORME
            }
            total = copie.execute("SELECT SUM(montant) FROM affectations").fetchone()[0]
        finally:
            copie.close()
    finally:
        reelle.close()

    print(
        f"Copie anonymisée : {sortie} "
        f"({sortie.stat().st_size} octets, {total} F affectés)"
    )
    print(
        "  "
        + ", ".join(f"{table} {nombre}" for table, nombre in resume.items())
    )
    print("  chiffres identiques à l'original, aucun nom réel, porteurs brouillés")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
