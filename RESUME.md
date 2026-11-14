# RESUME.md — Fonds d'Entraide

> **Document de reprise.** À lire en premier au début d'une session : état de
> l'application, architecture, commandes de vérification, pièges connus et
> prochaines étapes. La documentation de l'ancienne version Python est archivée
> dans `docs/historique/`.
>
> Dernière mise à jour : 13 novembre 2026.

## 1. Le projet en une phrase

Registre des cotisations d'un fonds d'entraide familial (7 clans, 46 grandes
familles, 46 lignées, 391 familles, 599 membres), devenu une application de
bureau Windows en Rust / Tauri 2, alimentée à l'origine par un classeur Excel
de 54 feuilles.

## 2. État au 13 novembre 2026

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
- Branche `main` synchronisée avec `origin` au 11 novembre. Les modifications du
  13 novembre — chemin de la base, logo, cette note — **ne sont pas encore
  commitées**.

## 3. Architecture

| Chemin | Rôle |
|---|---|
| `core/` | Cœur métier et accès SQLite, testé par `cargo test -p fonds-core` |
| `src-tauri/` | Coquille Tauri 2 : commandes, ouverture de la base, configuration |
| `ui/` | Interface HTML/CSS/JS embarquée, sans bundler ni réseau |
| `schema_v2.sql` | Schéma SQLite v2, embarqué dans le binaire |
| `scripts/docs.mjs` | Génère `ui/aide/guide.html` depuis `GUIDE_UTILISATEUR.md` |
| `scripts/logo.mjs` | Génère `ui/logo.svg` et les icônes `src-tauri/icons/` |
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

## 5. Vérifier avant de livrer

```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p fonds-core          # 40 tests : 5 unitaires, 21 acceptation,
                                  # 1 démo, 8 hiérarchie, 5 purge
cargo test -p fonds-app           # 4 tests : aide embarquée, chemin de la base
node tests/ui/fumee.mjs           # 110 appels Tauri simulés (Node requis)
cargo build -p fonds-app
```

La chaîne complète dépasse cinq minutes : la lancer en tâche de fond avec un
journal et un marqueur `FINI`, puis surveiller le fichier, plutôt qu'en une
seule commande synchrone qui peut être coupée.

## 6. Installeur Windows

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
CSP restrictive. Reste à confirmer à l'écran, car aucun test statique ne couvre
la CSP : ouvrir **Aide**, vérifier que le guide s'affiche et que **Imprimer**
fonctionne, puis enregistrer un versement.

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

- Le build échoue si `fonds-app.exe` tourne : fermer l'application d'abord.
- `target/release/nsis/x64/` est régénéré à chaque build (voir §6).
- Le faux DOM de `tests/ui/fumee.mjs` ne gère ni `classList.toggle`, ni
  `document.addEventListener`, ni `setAttribute` ; comparer les tableaux issus
  du contexte `vm` avec `Array.from(...)`.
- La CSP conserve `'unsafe-inline'` pour les scripts et les styles : les pages
  d'aide embarquent un bouton d'impression en `onclick` et des styles internes.
- `ui/aide/guide.html` et `schema_v2.sql` sont compilés dans le binaire : les
  déplacer casse le build.

## 10. Prochaines étapes

1. Committer les modifications du 13 novembre (chemin de la base, logo,
   `RESUME.md`, `README.md`) et pousser sur `origin`.
2. Installer `Fonds d'Entraide_0.1.0_x64-setup.exe` sur le poste et déposer
   `cotisations_v2.db` (et `sauvegardes\`) à côté de `fonds-app.exe` ou dans
   `%APPDATA%\bj.fonds.entraide` (§4).
3. Confirmer à l'écran l'aide, l'impression et un encaissement après la CSP.
4. Signer l'installeur si l'application est diffusée par téléchargement
   (procédure et limites dans le README, section « Signature numérique »).
5. Chiffrer la base au repos seulement si une exigence le demande : cela impose
   une gestion de mot de passe et de récupération.
6. Éventuellement, un index court dans `docs/historique/`.

## 11. Dépôt

- `origin` : https://github.com/yyracine/FondEntraide_Rust.git, branche `main`.
- Derniers commits : `920f1cb` archive des documents Python, `f76debf` section
  sécurité du README, `aad505e` retrait de l'application Python, `dc2339d`
  correctifs de sécurité, `8f824e8` aide intégrée.
- Aucun fichier de données nominatives n'a jamais été commité.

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
- `cargo test -p fonds-core` : 40 tests, 0 échec (5 unitaires, 21 acceptation,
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

**Reste à faire.** Rien pour l'installeur. La vérification à l'écran de la CSP
(§7 : Aide → guide → Imprimer) n'est toujours pas faite.

**Rappel pour l'utilisateur, sans rebuild.** L'application déjà installée
retrouve ses données si `cotisations_v2.db` (et `sauvegardes\`) sont copiés à
côté de `fonds-app.exe`, en général
`%LOCALAPPDATA%\Programs\Fonds d'Entraide\`.
