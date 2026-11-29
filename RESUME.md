# RESUME.md — Fonds d'Entraide

> **Document de reprise.** À lire en premier au début d'une session : état de
> l'application, architecture, commandes de vérification, pièges connus et
> prochaines étapes. La documentation de l'ancienne version Python est archivée
> dans `docs/historique/`.
>
> Dernière mise à jour : 29 novembre 2026.

## 1. Le projet en une phrase

Registre des cotisations d'un fonds d'entraide familial (7 clans, 46 grandes
familles, 46 lignées, 391 familles, 599 membres), devenu une application de
bureau Windows en Rust / Tauri 2, alimentée à l'origine par un classeur Excel
de 54 feuilles.

## 2. État au 29 novembre 2026

- **Portage terminé** : métier dans `core/`, coquille Tauri dans `src-tauri/`,
  interface dans `ui/`. L'ancienne application Python (Tkinter) a été retirée
  du dépôt ; son code reste dans l'historique Git, ses documents dans
  `docs/historique/`.
- **Fonctionnalités livrées** : navigation hiérarchique, encaissement avec
  ventilation sur plusieurs années, reçu imprimable, arriérés par exercice,
  fiche et édition des membres, tarif mensuel, exports CSV, sauvegardes,
  restauration vérifiée, purge en deux clics, mode démonstration, aide intégrée
  (guide + aide-mémoire A4), icône de l'application et installeur NSIS.
- **Audit de sécurité passé**, trois correctifs appliqués : SQLite corrigé via
  `libsqlite3-sys` 0.39.1, neutralisation des formules dans les exports CSV,
  Content-Security-Policy à la place de `csp: null`. Détail dans la section
  « Sécurité » du README.
- **Risques résiduels assumés** : installeur non signé (SmartScreen) et données
  non chiffrées au repos, protégées par la session Windows.
- **Changement de poste (13 novembre)** : l'application installée ne trouvait
  plus sa base ; le chemin est désormais résolu de façon portable (§4) et
  l'installeur a été reconstruit avec le correctif et le nouveau logo (§12).
- Branche `main` synchronisée avec `origin` au 29 novembre ; le dernier commit
  de code est `3b4f260` (notice et README relus pour qu'aucun des deux ne
  laisse croire que la base nominative fait partie du livrable), les commits
  qui le suivent ne touchant que le journal. Avant lui, `ed6b197` avait
  restauré le raccourci du menu Démarrer seulement si sa cible existe encore.
- **Tests et CI (27–28 novembre)** : les 56 tests du cœur passent en local, et
  `.github/workflows/ci.yml` exécute désormais les 47 tests d'acceptation, de
  hiérarchie et de purge sur `core/tests/base_test.db` — copie anonymisée de
  l'historique — sans jamais disposer de `cotisations_v2.db`. Le commit
  `6df468d` est poussé sur `main` et son premier passage de CI est vert : run
  `46144498400`, sur `windows-latest`, formatage, clippy, tests du cœur, tests
  de la coquille et fumée de l'interface, avec les 56 tests du cœur au lieu
  des 9 que la CI se permettait auparavant.
- **Application installée sur le poste (14 novembre)** : installeur NSIS posé,
  `cotisations_v2.db` déposée à côté de l'exécutable, aide, impression et
  encaissement vérifiés à l'écran.

## 3. Architecture

| Chemin | Rôle |
|---|---|
| `core/` | Cœur métier et accès SQLite, testé par `cargo test -p fonds-core` |
| `src-tauri/` | Coquille Tauri 2 : commandes, ouverture de la base, configuration |
| `ui/` | Interface HTML/CSS/JS embarquée, sans bundler ni réseau |
| `schema_v2.sql` | Schéma SQLite v2, embarqué dans le binaire |
| `scripts/docs.mjs` | Génère `ui/aide/guide.html` depuis `GUIDE_UTILISATEUR.md` |
| `scripts/logo.mjs` | Génère `ui/logo.svg` et les icônes `src-tauri/icons/` |
| `scripts/aide-memoire.sh` | Imprime `aide-memoire.pdf` depuis `aide-memoire.html` et contrôle la page |
| `scripts/base_test.py` | Fabrique et contrôle la base de test anonymisée des suites |
| `scripts/verifier.sh` | Enchaîne fmt, clippy, base de test, tests et fumée UI (`./scripts/verifier.sh`) |
| `scripts/installeur.mjs` | Régénère l'installeur NSIS, correctif `utils.nsh` compris, et le contrôle (`node scripts/installeur.mjs`) |
| `scripts/archive-livraison.mjs` | Compose l'archive « poste-neuf » — installeur, base réelle, `LISEZ-MOI` et empreintes — dans `D:\Documents\Dev\FreeBuff_Rust\Fond-Entraide-livraison`, hors du dépôt (`node scripts/archive-livraison.mjs`) |
| `scripts/installeur-client.mjs` | Compose l'installateur « clé en main » d'un poste client — désinstallation préalable, installation, base déposée dans le profil — et sa notice dans le dossier de livraison, puis l'éprouve dans `%TEMP%` (`node scripts/installeur-client.mjs`) |
| `tests/ui/fumee.mjs` | Test de fumée de l'interface avec un faux DOM |
| `GUIDE_UTILISATEUR.md` | Mode d'emploi du caissier (source du guide intégré) |
| `docs/historique/` | Documents de la version Python et de la migration |

Points structurants :

- `core/` interdit `unsafe` (`#![forbid(unsafe_code)]`) et n'a aucune dépendance
  à Tauri. `rusqlite` 0.41.1 embarque SQLite (feature `bundled`).
- `schema_v2.sql` est la seule source du schéma ; `core/src/demo.rs` l'embarque
  par `include_str!`. **Ne pas le déplacer** sans corriger ce chemin.
- Une seule fenêtre Tauri (`main`), permissions réduites à `core:default`,
  `withGlobalTauri: true` (l'interface utilise `window.__TAURI__`), CSP définie
  dans `src-tauri/tauri.conf.json`.
- `ui/aide/guide.html` est **généré** : modifier `GUIDE_UTILISATEUR.md`, puis
  lancer `node scripts/docs.mjs`. Ne jamais l'éditer à la main.
- `src-tauri/icons/icon.png`, `src-tauri/icons/icon.ico` et `ui/logo.svg` sont
  **générés** par `scripts/logo.mjs` (aucune dépendance) : modifier le dessin,
  puis lancer `node scripts/logo.mjs`.
- `aide-memoire.pdf` est **généré** depuis `aide-memoire.html` :
  `./scripts/aide-memoire.sh` imprime la feuille avec Edge sans fenêtre, puis
  vérifie qu'elle tient sur une page A4 et qu'elle cite les règles (adhésion,
  anticipation, refus d'un versement trop gros). Edge inscrit la date
  d'impression dans le fichier : le PDF ne sera jamais identique à l'octet,
  seulement à la page.
- `core/tests/base_test.db` est la base des suites `acceptation`, `hierarchie`
  et `purge` : une copie **anonymisée et brouillée** de l'historique, fabriquée
  par `python scripts/base_test.py` à partir de la base réelle — ouverte en
  lecture seule — et versionnée pour que la CI n'ait jamais besoin des
  599 membres. Elle garde les chiffres que les tests figent (identifiants,
  liens de parenté, exercices, échéances, montants, 7 clans, 391 familles,
  599 membres, 227 versements, 1 807 000 F), mais aucun quasi-identifiant ne
  désigne plus personne : noms, prénoms, téléphones et notes remplacés par des
  rangs, sexes et ordres de fratrie redistribués entre les membres, dates
  d'entrée, de sortie et de statut décalées de quelques jours par membre,
  versements réattribués à un autre membre avec une date décalée dans la même
  année et des numéros de reçu redistribués dans l'année. Le script relit la
  copie et refuse de l'écrire si un nom réel subsiste, si une valeur de sexe,
  d'ordre de fratrie ou de reçu a disparu, si un versement est resté sur son
  membre d'origine ou si un chiffre a bougé. `FONDS_BASE=cotisations_v2.db cargo
  test -p fonds-core` rejoue les mêmes suites sur une autre base.
- L'aide s'affiche dans une `iframe srcdoc` alimentée par la commande
  `lire_aide` ; les deux documents sont compilés dans le binaire.

## 4. Lancer et localiser les données

```
cargo run -p fonds-app
cargo run -p fonds-app -- --demo
```

Ordre de recherche de la base : variable `FONDS_DB`, puis `cotisations_v2.db`
à côté de l'exécutable, puis dans `%APPDATA%\bj.fonds.entraide` (le
`app_data_dir` de Tauri), puis à la racine du dépôt pour un binaire lancé
depuis les sources (candidate essayée seulement si le fichier existe, jamais
montrée à l'utilisateur). Si aucun fichier n'existe, l'application n'en crée
pas : elle affiche les deux emplacements où déposer la base. Sauvegardes dans
`sauvegardes/`, exports dans `exports/`, à côté de la base ouverte. En
démonstration, tout se passe dans `%TEMP%\fonds-entraide-demo.db`.

Les données nominatives ne sont **jamais** versionnées : `*.db`, `*.db-wal`,
`*.db-shm`, `*.xlsx`, `sauvegardes/` et `exports/` sont dans `.gitignore`.
Seule exception, `core/tests/base_test.db`, la base de test anonymisée : elle
est ignorée par `*.db` puis réactivée par `!core/tests/base_test.db`, et son
contenu ne porte plus un seul nom, prénom, téléphone ou note, ni une date ou un
versement encore rattaché à son membre réel (voir §3).

Cette copie est vérifiée, pas seulement lue : `python scripts/base_test.py
--verifier` la relit en lecture seule et échoue si un chiffre a bougé — schéma
v3, 7 clans, 391 familles, 599 membres, 227 versements, 1 807 000 F affectés —
ou si `integrity_check` ou `foreign_key_check` se plaignent. Sans cette garde,
une base tronquée ou remplacée en silence laisserait les 47 tests
d'intégration verts sans rien prouver.

## 5. Vérifier avant de livrer

```
./scripts/verifier.sh
```

Le script exécute les six étapes ci-dessous, dit laquelle échoue et renvoie
un code non nul dès qu'une seule a échoué — sans s'arrêter à la première, pour
donner l'ensemble d'un coup. Il ajoute `cargo build -p fonds-app` si l'on veut
l'exécutable, et ferme l'application avant de reconstruire l'installeur.

```
cargo +stable-x86_64-pc-windows-msvc fmt --all --check
cargo +stable-x86_64-pc-windows-gnu clippy --workspace --all-targets -- -D warnings
python scripts/base_test.py --verifier                   # schéma v3, 7 clans,
                                                         # 391 familles, 599 membres,
                                                         # 227 versements, 1 807 000 F
cargo +stable-x86_64-pc-windows-gnu test -p fonds-core   # 56 tests : 8 unitaires,
                                                         # 34 acceptation, 1 démo,
                                                         # 8 hiérarchie, 5 purge
cargo +stable-x86_64-pc-windows-gnu test -p fonds-app    # 6 tests : les deux
                                                         # documents embarqués, les
                                                         # chemins de la base,
                                                         # l'alignement du script
                                                         # sur la CI
node tests/ui/fumee.mjs                                  # 112 appels Tauri simulés
```

La sixième étape ne compile rien et prend moins d'une seconde : c'est la seule
qui demande Python 3 (`python` sur le `PATH`).

Ces contrôles tournent aussi sur GitHub Actions (`.github/workflows/ci.yml`), à
chaque poussée sur `main` et à chaque demande de fusion, dans le même ordre :
« Base de test conforme » y rejoue `--verifier` avant les tests du cœur. La CI
n'a pas la base réelle : `cargo test -p fonds-core` y travaille sur
`core/tests/base_test.db`, la copie anonymisée versionnée, si bien qu'elle
exécute les 56 tests du cœur au lieu d'en sauter 47. Comme les journaux du
runner ne se lisent pas sans jeton, deux gardes rendent le succès parlant :
l'étape du cœur compte les tests réellement exécutés et échoue si son total
n'est pas 56, et l'étape de conformité échoue dès qu'un chiffre de la base a
bougé.

Si l'application est ouverte pendant la vérification, `fonds-app.exe` verrouille
`target-gnu/debug/build/fonds-app/…/libresource.a` : le script de compilation
de la coquille échoue alors sur `os error 32`. Le script refait ces étapes dans
`target-clippy/`, plus lent la première fois (quelques minutes) et supprimable
sans risque ; il n'est donc pas nécessaire de fermer la caisse pour vérifier le
code. Un vrai `cargo build` dans `target-gnu` reste impossible tant que
l'application tourne.

La chaîne complète dépasse cinq minutes : la lancer en tâche de fond avec un
journal et un marqueur `FINI`, puis surveiller le fichier, plutôt qu'en une
seule commande synchrone qui peut être coupée.

## 6. Installeur Windows

Tout ce §6 est scripté : `node scripts/installeur.mjs` lance le build MSVC,
réapplique le correctif sur le `utils.nsh` régénéré, relance `makensis`,
recopie l'installeur et le vérifie : installation silencieuse dans `%TEMP%`,
empreinte de l'exécutable installé comparée à celle de
`target/release/fonds-app.exe`, raccourci du menu Démarrer, puis
désinstallation et contrôle des restes. La clé de désinstallation et le
raccourci d'une installation réelle sont mis de côté puis restaurés, l'essai
portant le même nom de produit. La remise en place vit dans un `finally` : elle
a donc lieu même si une étape du contrôle échoue en cours de route, l'erreur
étant remontée après restauration avec le chemin de la sauvegarde. Celle-ci
n'est effacée qu'en cas de succès complet ; sur échec, `cle.reg` et
`raccourci.lnk` restent dans `%TEMP%onds-installeur-sauvegarde`, et le script
Node les réimporte lui-même si le `finally` n'a pas pu s'exécuter. La procédure
manuelle ci-dessous reste la référence quand le script s'arrête.

```
npm i --no-save --prefix target/tauri-cli/wrapper @tauri-apps/cli@2
node target/tauri-cli/wrapper/node_modules/@tauri-apps/cli/tauri.js build
```

Lancer sous l'environnement MSVC du §12 (sinon `link.exe` introuvable). Sur ce
poste à 2 cœurs, une reconstruction complète en release prend **~2 h 30** :
passer par un `.bat` en tâche de fond avec un journal, pas par une commande
synchrone.

Avec NSIS 3.13, `makensis` s'arrête sur
`macro "NSISCOMCALL" requires 4 parameter(s), passed 6!` : les macros
`SetLnkAppUserModelId`, `SetShortcutTarget` et `IsShortcutTarget` de
`target/release/nsis/x64/utils.nsh` passent à `${IPersistFile::Load}` un chemin
qui contient des espaces (le nom du produit). Contournement : recopier le chemin
dans `$R9` avant **chaque** `${IPersistFile::Load}` (`STGM_READ` **et**
`STGM_READWRITE`) et `${IPersistFile::Save}`, et passer `"$R9"` **avec ses
guillemets** :

```
StrCpy $R9 "${shortcut}"
${IPersistFile::Load} $1 '("$R9", ${STGM_READ})'
```

Les guillemets sont indispensables : sans eux la compilation passe, mais le
`.lnk` ne se charge plus et la désinstallation laisse le raccourci du menu
Démarrer derrière elle (constaté le 13 novembre). Même traitement pour
`${IShellLink::SetPath}` avec `${target}`, via `$R8`. Puis relancer
`%LOCALAPPDATA%\tauri\NSIS\makensis.exe installer.nsi` **depuis**
`target/release/nsis/x64` et copier `nsis-output.exe` vers
`target/release/bundle/nsis/Fonds d'Entraide_0.1.0_x64-setup.exe`. Ce dossier
est régénéré à chaque build : le correctif est à refaire à chaque fois.

Test d'installation sans toucher au poste :

```
powershell -NoProfile -Command "Start-Process -FilePath '<installeur>' -ArgumentList '/S','/D=C:\Temp\fonds-test-install' -Wait"
```

Git Bash avale le chemin `/D=` : passer par PowerShell. Si `powershell.exe` non
élévé se bloque (constaté le 13 novembre), un `.bat` contenant
`start /wait "" "<installeur>" /S /D=C:\Temp\fonds-test-install`, lancé par
`cmd //c`, fait la même chose. Vérifier ensuite : code de sortie 0, `fonds-app.exe`
installé de même SHA-256 que `target/release/fonds-app.exe`, raccourci du menu
Démarrer créé, puis aucune `cotisations_v2.db` créée à côté de l'exécutable au
premier lancement (le correctif doit refuser un chemin inexistant). Désinstaller
en silence et vérifier que le dossier **et** le raccourci disparaissent : si le
raccourci reste, c'est le signe du patch NSIS sans guillemets (§6).

## 7. Sécurité — fait et à confirmer

Fait : `rusqlite` 0.41.1 / `libsqlite3-sys` 0.39.1 (RUSTSEC-2026-0459),
neutralisation des formules CSV (`=`, `+`, `@`, `-` suivi d'une expression),
CSP restrictive. Le dernier point ouvert — la CSP, qu'aucun test statique ne
couvre — a été confirmé à l'écran le 14 novembre 2026 sur l'application
installée : **Aide** affiche le guide, **Imprimer** fonctionne et un versement
s'enregistre.

## 8. Règles métier et conventions à ne pas casser

- Les totaux se calculent **depuis `affectations`**, jamais depuis
  `paiements.campagne_id` : un versement peut couvrir plusieurs années.
- Suppression, purge, restauration et annulation se font en **deux clics** dans
  l'interface, sans `confirm()` système.
- Une restauration vérifie l'intégrité et le schéma de la copie **avant**
  d'écrire, et prend une copie de sécurité au préalable.
- La purge est transactionnelle ; exercices et tarifs sont conservés, les
  numéros de reçus déjà utilisés ne sont jamais réattribués.
- Toute valeur venant de l'interface passe par des paramètres SQL liés ; les
  seuls noms de tables interpolés viennent de listes fermées.
- Les structures échangées avec le JavaScript sont en `camelCase`
  (`serde(rename_all = "camelCase")`).
- `chrono` est sans la feature `clock` : les dates passent par SQLite ou par des
  `NaiveDate` explicites.

## 9. Pièges connus

- Un build dans `target-gnu` échoue si `fonds-app.exe` tourne : la coquille ne
  peut pas réécrire `libresource.a` (`os error 32`). `scripts/verifier.sh`
  bascule alors sur `target-clippy/` ; pour un vrai build ou l'installeur,
  fermer l'application d'abord.
- `target/release/nsis/x64/` est régénéré à chaque build (voir §6).
- Le faux DOM de `tests/ui/fumee.mjs` ne gère ni `classList.toggle`, ni
  `document.addEventListener`, ni `setAttribute` ; comparer les tableaux issus
  du contexte `vm` avec `Array.from(...)`.
- La CSP conserve `'unsafe-inline'` pour les scripts et les styles : les pages
  d'aide embarquent un bouton d'impression en `onclick` et des styles internes.
- `ui/aide/guide.html` et `schema_v2.sql` sont compilés dans le binaire : les
  déplacer casse le build.

## 10. Prochaines étapes

Fait le 14 novembre : commit et push (`b81f9c5`), installation de l'installeur
avec sa base, vérification à l'écran de l'aide, de l'impression et d'un
encaissement.

Fait le 27–28 novembre : commit `6df468d` et push sur `main` de la base de test
anonymisée (`core/tests/base_test.db`, `scripts/base_test.py`,
`core/tests/commun/`, les trois suites, `.gitignore`, `ci.yml`, ce RESUME),
puis lecture du premier passage de la CI. Run `46144498400` vert sur
`windows-latest` : les cinq étapes passent (formatage, clippy, tests du cœur,
tests de la coquille, fumée de l'interface) et `cargo test -p fonds-core` y
exécute bien les 56 tests du cœur — 8 unitaires, 34 acceptation,
1 démonstration, 8 hiérarchie, 5 purge — sur la base anonymisée, sans
`cotisations_v2.db`. Vérifications locales vertes au même moment :
`./scripts/verifier.sh` (5 étapes alors, 6 depuis) et `cargo test -p fonds-core`
(56 tests).

Fait le 28 novembre : `90a06de` ajoute au script local la sixième étape de la
CI. `./scripts/verifier.sh` lance désormais `python scripts/base_test.py
--verifier` entre clippy et les tests du cœur, dans le même ordre que
`.github/workflows/ci.yml` ; le §5 la compte parmi les six étapes au lieu de
l'annoncer absente du script, et le tableau des scripts la mentionne.

Toujours le 28 novembre : `e7e4817` empêche les deux chemins de diverger. La
suite de la coquille relit `scripts/verifier.sh` et `.github/workflows/ci.yml`,
compare les six commandes dans l'ordre — toolchains du poste et
`CARGO_TARGET_DIR` mis à part — et échoue en affichant les deux listes dès
qu'elles se séparent. Le test voyage dans l'étape « Tests de la coquille » déjà
présente : aucune étape de plus en CI, et la coquille passe de 5 à 6 tests.

Toujours le 28 novembre : la colonne **Adhésion** apparaît dans le tableau,
les deux exports CSV et la liste imprimée (`d5938fb`), puis reçoit un seul
sens (`573819e`). Partout, elle donne la part des frais **déjà versée** :
`0` tant que rien n'est versé, `2 000` une fois soldés, cellule vide — le
« — » du tableau — quand l'exercice n'en porte pas. Le mot « réglé » quitte
les cellules et reste dans l'infobulle, qui rappelle le montant des frais et
ce qu'il en reste ; le dû total reste lisible dans **Reste**, qui inclut
toujours l'adhésion. Le test de fumée couvre les trois cas, au tableau comme
à l'export (soldée à 2 000, non versée à 0, sans adhésion : « — » et cellule
vide), grâce à deux fixtures ajoutées à la liste complète ; le guide (§5 et
§6) décrit ce sens unique et `ui/aide/guide.html` est régénéré par
`scripts/docs.mjs`. `./scripts/verifier.sh` vert (6 étapes), run
`46161985548` vert sur `windows-latest`.

Toujours le 28 novembre : `ed0597d` scripte l'archive « poste-neuf ».
`node scripts/archive-livraison.mjs` refuse de partir si `fonds-app.exe`
tourne, copie la base réelle — `D:\Applications\Fonds d'Entraide\cotisations_v2.db`
par défaut, `--base` sinon — avec sa garde `-wal`, compare les empreintes
SHA-256 de la source et de la copie, joint l'installeur et un `LISEZ-MOI.txt`
UTF-8 qui porte la procédure et les empreintes, puis écrit ses trois entrées
dans le dossier frère du dépôt,
`D:\Documents\Dev\FreeBuff_Rust\Fond-Entraide-livraison`, et non plus dans
`target/` ni dans le dépôt : ni `cargo clean` ni `git clean -xdf` ne l'effacent
désormais. L'archive livrée le 28 novembre y a été déplacée successivement
depuis `target/livraison` puis `livraison/` (2 932 124 o). Éprouvé : nominal
vert, refus quand l'application tourne, `--base` inexistant ou sans valeur
rejeté.

Toujours le 28 novembre : l'archive posée hors du dépôt est relue de bout en
bout. `tar.exe -xf` la décompresse sans erreur dans `%TEMP%` et rend ses trois
pièces — installeur 2 820 214 o, `cotisations_v2.db` 458 752 o, `LISEZ-MOI.txt`
2 483 o. `cmp` et l'empreinte `6e1ed9b2…c55682` confirment que la base extraite
est identique à l'octet près à `D:\Applications\Fonds d'Entraide\cotisations_v2.db`,
et l'installeur extrait porte l'empreinte `fd627ac6…e21677` de
`target/release/bundle/nsis\Fonds d'Entraide_0.1.0_x64-setup.exe` : les deux
viennent du même build. Le `LISEZ-MOI` (UTF-8, CRLF, daté du 28/11/2026) cite
les noms et les deux empreintes justes, et donne `%APPDATA%\bj.fonds.entraide`,
conforme à l'identifiant `bj.fonds.entraide` de `src-tauri/tauri.conf.json`, ou
le dossier d'installation comme second emplacement. Le dossier temporaire a été
supprimé ensuite : cette vérification n'écrit rien dans le dépôt.

Le 29 novembre : `scripts/installeur-client.mjs` compose un installateur « clé
en main » pour un poste client. Le .exe livré, écrit dans le dossier frère, ferme
l'application (fermeture douce puis forcée), copie la
base de l'installation précédente, exécute son désinstalleur en silencieux,
installe la version embarquée, dépose la base dans
`%APPDATA%\bj.fonds.entraide\cotisations_v2.db` — une base déjà présente
restant sous `<nom>.avant-installation` — puis propose de lancer l'application ;
aucun droit administrateur n'est demandé. Tauri ne passe pas par sa page de
réinstallation en mode silencieux : la désinstallation préalable est donc bien
faite par l'enveloppe. Éprouvé : variante d'essai installée dans `%TEMP%`,
exécutable installé de même empreinte que `target/release/fonds-app.exe`, base
déposée à l'identique, deux copies de sauvegarde (ancienne installation et
profil) fidèles, désinstallation propre, clé et raccourci réels restaurés.
Livrable : `Fonds-Entraide-installation-client.exe`, 2 963 211 octets,
`cfd67ee6…`. Le dossier de livraison ne garde que ce .exe : l'archive
`Fonds-Entraide-poste-neuf.zip` y a été retirée le 29 novembre (elle se régénère
par `node scripts/archive-livraison.mjs`). Une courte notice,
`LISEZ-MOI-installation-client.txt`, est écrite à côté du livrable par le même
script : double-clic, écran SmartScreen d'un installeur non signé, emplacement
de la base dans le profil et sort d'une installation précédente.

Toujours le 29 novembre : le profil `%APPDATA%\bj.fonds.entraide` est vidé,
sa base ne faisant que doubler celle de `D:\Applications\Fonds d'Entraide`,
que l'application lit d'abord (§4). Avant suppression, cette base est copiée
telle quelle dans `cotisations_v2-2026-11-29.db` — 458 752 octets, identique à
l'octet, empreinte `6e1ed9b2…c55682` — et les deux `.avant-installation`,
plus les fichiers `-wal` (sans transaction) et `-shm`, disparaissent avec
elle ; le dossier reste vide. Cette copie est une donnée nominative, pas un
livrable : elle est rangée dans `..\Fond-Entraide-livraison\donnees-nominatives\`,
sous-dossier distinct qui ne part jamais chez le client. La racine du dossier
de livraison ne garde donc que le .exe et sa notice.

Toujours le 29 novembre : les données d'essais restées à la racine du dépôt
sont triées, après un audit mené uniquement sur des copies dans `%TEMP%`. Les
copies portaient la même base que celle en service — 599 membres, 227
paiements, 1 807 000 F — à la colonne `membres.date_entree` près. Trois pièces
sont archivées dans `..\Fond-Entraide-livraison\donnees-nominatives`, sous-dossier
qui ne part jamais chez le client : `cotisations.db` (339 968 o, la base de
l'ancienne application Python, `46615a29…8282cc`) et les deux seuls témoins
des corrections de noms, `avant_correction_noms_20261109_134410.db`
(335 872 o) et `avant_correction_prenoms_20261109_134650.db` (339 968 o),
empreintes comparées à la source avant suppression. Le reste est retiré :
24 fichiers, 5 204 210 octets (4,96 Mio) — `cotisations_backup_test1.db`,
`cotisations_v2.db` de la racine avec ses `-shm` et `-wal`, `familles.db`, les
six bases de `sauvegardes/` et les huit fichiers de `sauvegardes/archives/`,
les quatre CSV d'`exports/`, dont un nominatif. Tous étaient ignorés par Git
et aucun n'était versionné. La base en service
`D:\Applications\Fonds d'Entraide\cotisations_v2.db` n'a pas été ouverte et
garde l'empreinte `6e1ed9b2…c55682` ; `core/tests/base_test.db`, anonymisée et
versionnée, est intacte.

Toujours le 29 novembre : la notice du livrable et le README sont relus pour
qu'aucun des deux ne laisse croire que la base nominative accompagne le
livrable. Le §5 de la notice, produite par `scripts/installeur-client.mjs`,
ajoute que le .exe est le seul fichier de données remis et que rien d'autre
n'accompagne l'installation ; le texte déjà déposé dans le dossier de
livraison reçoit les mêmes mots sans relancer le script, et reste donc
identique à ce qu'il écrirait. Le README, dont la phrase sur l'archive
laissait entendre que le zip « poste-neuf » — qui contient la base réelle —
stationnait dans le dossier, précise que cette archive n'est pas conservée à
la racine du dossier de livraison, laquelle ne garde que le .exe et sa
notice. Commit `3b4f260`, run 39 vert.

Restent des décisions optionnelles :

1. Signer l'installeur si l'application est diffusée par téléchargement
   (procédure et limites dans le README, section « Signature numérique »).
2. Chiffrer la base au repos seulement si une exigence le demande : cela impose
   une gestion de mot de passe et de récupération.
3. Éventuellement, un index court dans `docs/historique/`.

Les axes d'amélioration proposés le 14 novembre, à exploiter dans la semaine,
sont détaillés au §13.

## 11. Dépôt

- `origin` : https://github.com/yyracine/FondEntraide_Rust.git, branche `main`.
- Derniers commits : `3b4f260` notice et README relus pour que la base
  nominative ne passe pas pour un livrable, `ed6b197` raccourci du menu
  Démarrer restauré seulement si sa cible existe encore, `dfda23a` notice du
  livrable écrite par le script
  avec l'empreinte du .exe, `4b760db` installateur client « clé en main »
  (désinstallation préalable en silencieux, base déposée dans le profil,
  livrable unique éprouvé dans `%TEMP%`), `f4f2a79` archive de livraison sortie
  du dépôt, dans `..\Fond-Entraide-livraison`, `ed0597d` archive de livraison
  « poste-neuf » composée
  par un script (`scripts/archive-livraison.mjs`), `4ffdeb8` restauration de
  la clé et du raccourci
  garantie même quand le contrôle échoue (sauvegarde conservée), `33df213` clé
  et raccourci d'une installation réelle sauvegardés puis restaurés pendant le
  contrôle, `d1626ec` script
  d'installeur NSIS versionné (correctif `utils.nsh` et contrôle automatiques),
  `573819e` colonne Adhésion unifiée
  et trois cas de fumée (soldée, non versée, sans adhésion), `d5938fb`
  colonne Adhésion au tableau, aux exports CSV et à la liste imprimée,
  `e7e4817` test d'alignement du script local sur la CI, `90a06de` sixième
  étape de `scripts/verifier.sh` (base de test vérifiée aussi en local),
  `6df468d` base de test anonymisée et 56 tests dans la CI,
  `a965ee3` script d'aide-mémoire, `fa54331` CI limitée aux tests qui se
  passent de la base, `1606c33` correctif d'anticipation et cinq tests,
  `24c8776` première CI, `3174210` aide-mémoire au niveau du code et caches
  ignorés, `c05877d` exercice orphelin conservé, `0eb4046` script de
  vérification.
- CI : runs `46149701453` sur `90a06de`, `46151066307` sur `e7e4817`,
  `46157254923` sur `d5938fb`, `46161985548` sur `573819e`,
  `46174345391` (run 17) sur `d1626ec`, `46175998606` (run 18) sur `33df213`,
  `46179693362` (run 19) sur `4ffdeb8`, `46180454504` (run 20) sur `917e96d`,
  `46180959781` (run 21) sur `8a858fb`, `46182653538` (run 23) sur `ed0597d`,
  `46184996890` (run 24) sur `6f89740`, `46186095407` (run 25) sur `f4f2a79`,
  `46273101906` (run 31) sur `4b760db`, `46274210730` (run 33) sur `dfda23a`,
  `46275525756` (run 35) sur `ed6b197` et `46285262422` (run 39) sur
  `3b4f260`,
  verts sous `windows-latest`, avec
  leurs six étapes de contrôle vertes — formatage,
  clippy, « Base de test conforme » avant les tests du cœur, tests de la
  coquille, fumée de l'interface.
- Convention : cette liste s'arrête au run 39. Un commit qui ne touche que ce
  journal n'y ajoute pas son propre run, sinon chaque mise à jour du §11
  demanderait un commit de plus pour consigner le run du commit précédent, sans
  fin. Seuls les commits de code, de tests ou de configuration y entrent, avec
  leur run une fois vert ; pour un commit de journal, l'historique Git et
  l'onglet Actions suffisent.
- Aucun fichier de données nominatives n'a jamais été commité. Une seule base
  est versionnée : `core/tests/base_test.db`, la copie anonymisée de
  l'historique, sans un nom, un prénom, un téléphone ni une note réels.

## 12. État du poste — toolchain installée (13 novembre 2026)

**Motif.** Changement de poste : l'application installée ne trouvait plus la
base. Corrigé dans `src-tauri/src/main.rs` (voir §4), compilé, testé, et
l'installeur a été reconstruit puis vérifié (« Reconstruit le 13 novembre »
ci-dessous).

**Installé sur le poste.**

- `rustup` + `rustc`/`cargo` 1.100.0, profil minimal avec `rustfmt` et `clippy`,
  dans `%USERPROFILE%\.cargo\bin` (le PATH utilisateur a été mis à jour).
- Visual Studio 2022 Build Tools, charge `VCTools` : MSVC **14.44.35207**
  complet (`VC\Tools\MSVC\14.44.35207\bin` et `lib`).
- SDK Windows **10.0.26100.0** : complet (`Lib\10.0.26100.0\um\x64` : 482
  fichiers, `dbghelp.lib` présent). L'installation interrompue a été reprise et
  terminée.
- Node.js **26.13.1** (`C:\Program Files\nodejs`), installé après coup :
  `tests/ui/fumee.mjs` et le CLI Tauri par npm sont utilisables.

**Vérifié le 13 novembre** (machine à 2 cœurs : ~25 min pour le cœur, ~1 h pour
l'application) :

- `cargo fmt --all --check` : OK ;
- `cargo test -p fonds-core` : 50 tests, 0 échec (8 unitaires, 28 acceptation,
  1 démo, 8 hiérarchie, 5 purge) ;
- `cargo test -p fonds-app` : 4 tests, 0 échec (les 3 ajoutés couvrent le chemin
  de la base) ;
- `cargo clippy --workspace --all-targets -- -D warnings` : OK ;
- `node tests/ui/fumee.mjs` : OK (110 appels Tauri simulés).

**Pièges rencontrés, à ne pas revivre.**

- `vcvars64.bat` échoue (`vswhere.exe` introuvable : l'installateur VS n'est
  pas complet). Contournement utilisé :
  `%TEMP%\fonds-toolchain\build_test.bat` fixe `PATH`, `INCLUDE` et `LIB`
  directement sur MSVC 14.44.35207 et le SDK 10.0.26100.0, puis lance cargo.
- Git Bash expose un `link.exe` MSYS qui masque celui de MSVC : sans
  `VC\Tools\MSVC\14.44.35207\bin\Hostx64\x64` en **tête** de `PATH`, rustc
  appelle le mauvais `link` (« extra operand »).
- L'installateur VS ne se relance pas tant qu'une instance tourne
  (« Another instance is running », mutex `DevdivInstallerUI`) ; ses journaux
  sont dans `%TEMP%\dd_installer_*.log` et `%TEMP%\dd_setup_*.log`.
- Le SDK s'installe par `winsdksetup.exe`, présent dans
  `C:\ProgramData\Microsoft\VisualStudio\Packages\Win11SDK_10.0.26100,version=10.0.26100.18,productarch=neutral\`.
  C'est lui qui avait été interrompu : sa reprise a complété `dbghelp.lib`.
- L'élévation UAC est fragile : plusieurs invites ont été annulées, ce qui tue
  l'installateur en cours de route. Rester devant l'écran pendant l'opération.
- Sans `node`, `node scripts/docs.mjs`, `node tests/ui/fumee.mjs` et le CLI
  Tauri par npm sont indisponibles ; Node 26.13.1 a depuis été installé, et
  `cargo install tauri-cli --locked` reste le repli.

**Reconstruit le 13 novembre (après-midi).**

- Build release complet : ~2 h 30, `target/release/fonds-app.exe` du 13/11 à
  13:02 (nouvel icône compris).
- NSIS : `NSISCOMCALL` contourné comme au §6, `makensis` OK (seul avertissement :
  `LangString "choowHowToInstall"` absente de la table française, sans effet).
- Installeur : `Fonds d'Entraide_0.1.0_x64-setup.exe`, 2 801 073 o,
  SHA-256 `f7ddfc05b64d73cb574d265349763559978afbc09f07fc7257372394cc4457aa`.
- Installation silencieuse dans `C:\Temp\fonds-test-install` : code 0, raccourci
  du menu Démarrer créé, `fonds-app.exe` installé de même empreinte que
  `target/release/fonds-app.exe` (`33078a80…52b47d0`).
- Lancement depuis le dossier d'installation : le processus démarre et **aucune
  base vide n'est créée** (`cotisations_v2.db` absent) — le correctif du chemin
  refuse bien d'ouvrir un chemin inexistant.
- Désinstallation silencieuse : code 0, dossier, raccourci et entrée de
  désinstallation supprimés, `%APPDATA%\bj.fonds.entraide` non créé.

**Reste à faire.** Rien : installeur reconstruit et vérifié, application
installée avec sa base, aide et impression confirmées à l'écran le 14 novembre.

**Rappel pour l'utilisateur, sans rebuild.** L'application déjà installée
retrouve ses données si `cotisations_v2.db` (et `sauvegardes\`) sont copiés à
côté de `fonds-app.exe`, en général
`%LOCALAPPDATA%\Programs\Fonds d'Entraide\`.

## 13. Axes d'amélioration (proposés le 14 novembre 2026)

Constat de départ : le socle est sain — WAL, `PRAGMA integrity_check` et
`foreign_key_check` au démarrage, vues `v_paiements_incoherents` et
`v_affectations_depassement`, restauration vérifiée avant écriture, rotation des
sauvegardes. Les manques sont dans l'exploitation, pas dans le métier.

Chaque axe indique le **pourquoi** (ancré dans le code), l'**effort** (ordre de
grandeur) et le **fini quand** (critère vérifiable). Les efforts supposent ce
poste à 2 cœurs, build release ~2 h 30. Les lettres repèrent les axes d'une
session à l'autre ; elles ne suivent pas l'ordre de lecture — **K**, ajouté
après coup, est rangé avec les axes de pérennité.

### Priorité 1 — à faire d'abord

**A. Journal de diagnostic.** `src-tauri/src/main.rs` n'écrit aucun journal
(`eprintln!`, `log::`) : en cas d'incident chez un utilisateur, il n'y a rien à
lire. Ajouter `%APPDATA%\bj.fonds.entraide\journal.log` (rotation à 1 Mo), y
tracer le démarrage, le chemin de la base trouvée et les emplacements essayés,
les erreurs de commande, puis un bouton **Exporter un diagnostic** joignant
version, chemin de base, chemins essayés et dernières lignes.
*Effort* : faible, ~1 jour. *Fini quand* : le fichier existe après un lancement
et le bouton produit une archive lisible sans l'application.

**B. Mises à jour automatiques.** L'incident de novembre vient d'une copie
installée restée sur l'ancien code. Utiliser `tauri-plugin-updater` avec un
`latest.json` signé publié sur GitHub Releases ; prérequis : une paire de clés
d'update, distincte de la signature Authenticode. Vérifier au lancement, proposer
la mise à jour, ne jamais l'imposer.
*Effort* : ~1 jour après la signature. *Fini quand* : une version 0.1.1 publiée
est proposée à une 0.1.0 installée, et refusée si la signature ne correspond pas.

**C. Sauvegarde automatique et rappel.** `core/src/sauvegardes.rs` fait déjà la
rotation ; seul le déclencheur manque — tout est manuel. Copie automatique à la
fermeture (ou au premier lancement du jour) et bandeau « dernière sauvegarde :
il y a N jours » au-delà d'un seuil.
*Effort* : faible. *Fini quand* : une journée d'utilisation produit une
sauvegarde sans clic, et le bandeau apparaît sur une base sans sauvegarde
récente.

### Priorité 2 — confort du caissier

**D. Raccourcis clavier.** `ui/app.js` ne gère aucun `keydown` : tout passe par
la souris alors que la saisie est répétitive. `Ctrl+F` recherche globale,
`Ctrl+Entrée` encaisser, `Échap` annuler la feuille ouverte, `F2` éditer le
membre, `Ctrl+P` reçu. Ne pas intercepter une saisie en cours dans un champ.
*Effort* : faible, très rentable. *Fini quand* : chaque raccourci est couvert
par `tests/ui/fumee.mjs` et documenté au §2 du guide.

**E. État de caisse imprimable.** Les totaux existent, mais aucun document de
« recettes du jour / de la semaine / de l'exercice » ventilé par clan et par
mode de paiement — le champ `mode` (`core/src/domaine.rs`) est sous-exploité.
Reprendre la mise en page A4 du reçu et de l'aide-mémoire.
*Effort* : moyen. *Fini quand* : l'état s'imprime depuis l'application et ses
totaux rejoignent ceux des compteurs à l'écran.

**F. Fiche de relance des arriérés.** Les arriérés sont calculés mais rien ne
les met en forme pour relancer : liste par grande famille (nom, téléphone, mois
dus, montant), imprimable ou exportable en CSV.
*Effort* : faible-moyen, réutilise l'existant. *Fini quand* : la fiche ne
contient que des membres réellement en retard, montants vérifiés par un test.

### Priorité 3 — pérennité

**G. Migrations de schéma.** `core/src/db.rs` refuse tout `user_version`
différent de 2 : la première évolution du schéma rendrait toutes les bases
existantes illisibles. Introduire des migrations versionnées, avec sauvegarde
automatique avant application et refus net si la base est plus récente que le
binaire.
*Effort* : moyen. *Fini quand* : une base v2 migre vers la version suivante
sans perte, et un test couvre ce chemin.

**H. Version visible et signature.** Afficher la version (et l'exercice courant)
en pied d'interface évite les doutes au téléphone ; signer l'installeur supprime
l'avertissement SmartScreen (procédure dans le README, section « Signature
numérique »).
*Effort* : faible pour la version, administratif pour la signature.

**K. Emplacement des données.** `chemin_base()` privilégie aujourd'hui le
dossier de l'exécutable : sur une installation NSIS `currentUser`, la base vit
donc typiquement dans `%LOCALAPPDATA%\Programs\Fonds d'Entraide\`, mêlée aux
fichiers de l'application. Vérifié dans `installer.nsi` : une désinstallation
n'efface que `fonds-app.exe` et `uninstall.exe`, puis `RMDir $INSTDIR` — qui
échoue sans rien détruire dès que le `.db` est présent. D'où deux défauts : un
dossier fantôme laissé après désinstallation, et des données qu'un nettoyage
manuel du dossier « Programmes » emporterait.

Cible : privilégier `%APPDATA%\bj.fonds.entraide` pour les bases nouvelles,
garder la lecture du dossier de l'exécutable pour compatibilité, et offrir un
bouton **Déplacer les données vers le dossier utilisateur** qui ferme la base,
la copie par l'API de sauvegarde SQLite (WAL compris), vérifie l'intégrité à
destination puis bascule le chemin. Pour les installations existantes : au
premier lancement, si une base est à côté de l'exécutable et aucune dans
`%APPDATA%`, **proposer** le déplacement, jamais l'imposer.
*Effort* : moyen. *Fini quand* : une installation neuve crée sa base dans
`%APPDATA%`, une installation existante se déplace en un clic avec des
compteurs identiques avant et après, et une désinstallation ne laisse plus de
dossier fantôme.

> À ne pas confondre avec le partage entre postes : même après K, il n'y a
> toujours aucune fusion possible entre deux bases divergentes. La base du
> caissier reste l'unique source de vérité pendant les essais.

### Priorité 4 — qualité interne

**I. Tests de la coquille Tauri.** 4 tests seulement dans `cargo test -p
fonds-app`, alors que `src-tauri/src/main.rs` expose 31 commandes ; le cœur (40
tests) et l'interface (test de fumée) sont mieux couverts. Ajouter des tests
d'intégration sur une base temporaire exerçant les commandes principales :
encaisser, supprimer un paiement, exporter, purger, créer/renommer/supprimer un
nœud.
*Effort* : moyen, très rentable avant toute évolution du schéma.

**J. Thème clair.** L'interface est sombre uniquement (`color-scheme: dark`) ;
une permanence en plein jour gagnerait à un thème clair. À ne faire que si le
besoin se confirme : c'est de la finition sur ~1 200 lignes de CSS.

### Ordre conseillé dans la semaine

1. **A** (journal) puis **C** (sauvegarde auto) : petits, immédiats, ils
   sécurisent l'exploitation sans toucher au métier.
2. **D** (raccourcis) : gain quotidien pour le caissier, risque faible.
3. **I** (tests Tauri) avant **G** (migrations) et **K** (emplacement des
   données) : on ne migre pas un schéma qu'on ne sait pas tester, et on ne
déplace pas des données qu'on ne sait pas vérifier.
4. **B** (mises à jour) et **E**/**F** (états imprimés) selon le temps restant.

### Hors périmètre, assumé

Multi-utilisateurs avec rôles, chiffrement au repos, version web, ORM :
complexité disproportionnée pour un caissier, un poste, des données familiales.
Le chiffrement reste une décision conditionnée à une exigence explicite (§10).

> Les chiffres de couverture cités ci-dessus (40 tests cœur, 4 tests app,
> 31 commandes) sont ceux du 14 novembre 2026 : les réactualiser au fil de
> l'avancement.
