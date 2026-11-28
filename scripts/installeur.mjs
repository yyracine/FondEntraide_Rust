//! Régénère l'installeur NSIS de Windows, correctif `utils.nsh` compris :
//!
//!     node scripts/installeur.mjs
//!
//! 1. lance `tauri build` sous l'environnement MSVC (RESUME §6 et §12) ;
//! 2. si `makensis` s'arrête sur `NSISCOMCALL`, réapplique le correctif des
//!    macros sur le `utils.nsh` régénéré — `$R9` avant chaque
//!    `IPersistFile::Load`/`Save`, `$R8` pour `IShellLink::SetPath` — puis
//!    relance `makensis` ;
//! 3. recopie `nsis-output.exe` dans `target/release/bundle/nsis/` ;
//! 4. contrôle le résultat : installation silencieuse dans un dossier
//!    temporaire, empreinte de l'exécutable installé comparée à
//!    `target/release/fonds-app.exe`, raccourci du menu Démarrer, puis
//!    désinstallation et disparition du dossier, du raccourci et de la clé.
//!
//! Aucune donnée réelle n'est touchée : l'application n'est jamais lancée et
//! l'installation d'essai vit dans `%TEMP%`. Le code de sortie vaut 1 dès
//! qu'une étape échoue.

import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ici = path.dirname(fileURLToPath(import.meta.url));
const racine = path.resolve(ici, "..");

const conf = JSON.parse(
  fs.readFileSync(path.join(racine, "src-tauri", "tauri.conf.json"), "utf8"),
);
const produit = conf.productName;
const version = conf.version;

const cible = path.join(racine, "target", "release");
const exe = path.join(cible, "fonds-app.exe");
const dossierNsis = path.join(cible, "nsis", "x64");
const utilsNsh = path.join(dossierNsis, "utils.nsh");
const sortieNsis = path.join(dossierNsis, "nsis-output.exe");
const cli = path.join(
  racine,
  "target",
  "tauri-cli",
  "wrapper",
  "node_modules",
  "@tauri-apps",
  "cli",
  "tauri.js",
);
const installeur = path.join(
  cible,
  "bundle",
  "nsis",
  `${produit}_${version}_x64-setup.exe`,
);
const dossierEssai = path.join(os.tmpdir(), "fonds-installeur-test");
const dossierSauvegarde = path.join(os.tmpdir(), "fonds-installeur-sauvegarde");
const sauvegardeCle = path.join(dossierSauvegarde, "cle.reg");
const sauvegardeRaccourci = path.join(dossierSauvegarde, "raccourci.lnk");

const dire = (message) => console.log(message);
const echouer = (message) => {
  throw new Error(message);
};

function executer(programme, arguments_, options = {}) {
  const r = spawnSync(programme, arguments_, {
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
    ...options,
  });
  if (r.error) echouer(`${programme} : ${r.error.message}`);
  return { code: r.status, sortie: `${r.stdout ?? ""}${r.stderr ?? ""}` };
}

const finDeJournal = (sortie) =>
  sortie
    .trim()
    .split(/\r?\n/)
    .slice(-12)
    .join("\n");

/* ------------------------------- build --------------------------------- */

function trouverVcvars() {
  const candidats = [
    "C:\\Program Files (x86)\\Microsoft Visual Studio\\2022\\BuildTools\\VC\\Auxiliary\\Build\\vcvars64.bat",
    "C:\\Program Files\\Microsoft Visual Studio\\2022\\BuildTools\\VC\\Auxiliary\\Build\\vcvars64.bat",
    "C:\\Program Files\\Microsoft Visual Studio\\2022\\Community\\VC\\Auxiliary\\Build\\vcvars64.bat",
    "C:\\Program Files\\Microsoft Visual Studio\\2022\\Professional\\VC\\Auxiliary\\Build\\vcvars64.bat",
  ];
  const trouve = candidats.find((c) => fs.existsSync(c));
  if (trouve) return trouve;

  const vswhere =
    "C:\\Program Files (x86)\\Microsoft Visual Studio\\Installer\\vswhere.exe";
  if (fs.existsSync(vswhere)) {
    const { sortie } = executer(vswhere, [
      "-latest",
      "-products",
      "*",
      "-requires",
      "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
      "-property",
      "installationPath",
    ]);
    const base = (sortie ?? "").trim().split(/\r?\n/)[0];
    if (base) {
      const p = path.join(base, "VC", "Auxiliary", "Build", "vcvars64.bat");
      if (fs.existsSync(p)) return p;
    }
  }
  echouer(
    "vcvars64.bat introuvable : installer les Build Tools MSVC (RESUME §12).",
  );
}

function verifierExeLibre() {
  if (!fs.existsSync(exe)) return;
  try {
    fs.closeSync(fs.openSync(exe, "r+"));
  } catch {
    echouer(
      "target/release/fonds-app.exe est ouvert : fermer la fenêtre de l'application puis relancer.",
    );
  }
}

function lancerBuild(vcvars) {
  if (!fs.existsSync(cli)) {
    echouer(
      `CLI Tauri absent (${path.relative(racine, cli)}) : voir RESUME §6, « npm i --no-save --prefix target/tauri-cli/wrapper @tauri-apps/cli@2 ».`,
    );
  }
  const bat = path.join(os.tmpdir(), "fonds-tauri-build.bat");
  if (bat.includes(" ")) {
    echouer(`chemin temporaire avec espace, non gérable par cmd : ${bat}`);
  }
  fs.writeFileSync(
    bat,
    [
      "@echo off",
      `call "${vcvars}" >nul || exit /b 2`,
      `cd /d "${racine}" || exit /b 3`,
      `node "${cli}" build`,
    ].join("\r\n") + "\r\n",
  );
  dire("== build Tauri (release, MSVC) ==");
  const { code, sortie } = executer("cmd.exe", ["/c", bat]);
  fs.rmSync(bat, { force: true });

  if (code === 0) {
    if (!fs.existsSync(installeur)) {
      echouer("le build a rendu 0 sans produire d'installeur dans bundle/nsis.");
    }
    dire("build terminé : NSIS a empaqueté l'installeur sans correctif.");
    return true;
  }
  if (!/NSISCOMCALL|Failed to bundle app with makensis/i.test(sortie)) {
    echouer(`build en échec (code ${code}) :\n${finDeJournal(sortie)}`);
  }
  dire("makensis a échoué sur NSISCOMCALL : le correctif de utils.nsh reprend.");
  return false;
}

/* ---------------------------- correctif NSIS --------------------------- */

// Les macros `SetLnkAppUserModelId`, `SetShortcutTarget` et `IsShortcutTarget`
// passent un chemin contenant des espaces à `${IPersistFile::Load}` ; NSIS 3.13
// sépare alors les paramètres et s'arrête. On recopie le chemin dans `$R9`
// (et la cible dans `$R8`) juste avant, guillemets conservés. Idempotent : une
// ligne déjà corrigée est laissée telle quelle.
function corrigerUtils() {
  if (!fs.existsSync(utilsNsh)) {
    echouer(
      `utils.nsh absent (${path.relative(racine, utilsNsh)}) : le build n'a pas produit le dossier nsis.`,
    );
  }
  const avant = fs.readFileSync(utilsNsh, "utf8");
  const sortie = [];
  let corrections = 0;

  for (const brut of avant.split("\n")) {
    const fin = brut.endsWith("\r") ? "\r" : "";
    let ligne = fin ? brut.slice(0, -1) : brut;
    const indentation = (ligne.match(/^\s*/) ?? [""])[0];
    const precedente = sortie.length > 0 ? sortie[sortie.length - 1] : "";

    if (
      ligne.includes("${IPersistFile::Load} $1") ||
      ligne.includes("${IPersistFile::Save} $1")
    ) {
      if (ligne.includes('"${shortcut}"')) {
        if (!precedente.includes("StrCpy $R9")) {
          sortie.push(indentation + 'StrCpy $R9 "${shortcut}"');
          corrections += 1;
        }
        ligne = ligne.replace('"${shortcut}"', '"$R9"');
      }
    } else if (ligne.includes("${IShellLink::SetPath} $0")) {
      if (ligne.includes('(w "${target}")')) {
        if (!precedente.includes("StrCpy $R8")) {
          sortie.push(indentation + 'StrCpy $R8 "${target}"');
          corrections += 1;
        }
        ligne = ligne.replace('(w "${target}")', '(w "$R8")');
      }
    }

    sortie.push(ligne + fin);
  }

  if (corrections === 0) {
    echouer(
      "aucune macro à corriger : le gabarit NSIS a changé, relire target/release/nsis/x64/utils.nsh.",
    );
  }
  fs.writeFileSync(utilsNsh, sortie.join("\n"));
  dire(`${corrections} ligne(s) du correctif appliquées à utils.nsh.`);
}

function trouverMakensis() {
  const candidats = [
    process.env.LOCALAPPDATA
      ? path.join(process.env.LOCALAPPDATA, "tauri", "NSIS", "makensis.exe")
      : "",
    "C:\\Program Files (x86)\\NSIS\\makensis.exe",
  ];
  const trouve = candidats.find((c) => c && fs.existsSync(c));
  if (!trouve) {
    echouer(
      "makensis introuvable : le CLI Tauri le télécharge au premier build, sinon installer NSIS.",
    );
  }
  return trouve;
}

function empaqueter() {
  if (!fs.existsSync(path.join(dossierNsis, "installer.nsi"))) {
    echouer("installer.nsi absent : le build n'a pas généré le script NSIS.");
  }
  const makensis = trouverMakensis();
  dire("== makensis ==");
  const { code, sortie } = executer(makensis, ["installer.nsi"], {
    cwd: dossierNsis,
  });
  if (code !== 0) {
    echouer(`makensis a échoué (code ${code}) :\n${finDeJournal(sortie)}`);
  }
  if (!fs.existsSync(sortieNsis)) {
    echouer("makensis a rendu 0 sans produire nsis-output.exe.");
  }
  fs.mkdirSync(path.dirname(installeur), { recursive: true });
  fs.copyFileSync(sortieNsis, installeur);
  dire(`installeur écrit : ${path.relative(racine, installeur)}`);
}

/* ----------------------------- vérification ---------------------------- */

const empreinte = (fichier) =>
  createHash("sha256").update(fs.readFileSync(fichier)).digest("hex");

const ps = (texte) => `'${texte.replace(/'/g, "''")}'`;

// Remet en place la clé de désinstallation et le raccourci d'une installation
// réelle à partir des fichiers mis de côté. Sans effet quand rien n'a été
// sauvegardé ; idempotent, donc rejouable sans risque.
function restaurerInstallationReelle() {
  const cle = fs.existsSync(sauvegardeCle);
  const lien = fs.existsSync(sauvegardeRaccourci);
  if (!cle && !lien) return false;

  const lignes = ["$ErrorActionPreference = 'Continue'"];
  if (cle) lignes.push(`& reg.exe import ${ps(sauvegardeCle)} | Out-Null`);
  if (lien) {
    const cible = path.join(
      process.env.APPDATA ?? "",
      "Microsoft\\Windows\\Start Menu\\Programs",
      `${produit}.lnk`,
    );
    lignes.push(
      `Copy-Item -LiteralPath ${ps(sauvegardeRaccourci)} -Destination ${ps(cible)} -Force`,
    );
  }

  const fichier = path.join(os.tmpdir(), "fonds-installeur-restauration.ps1");
  fs.writeFileSync(fichier, lignes.join("\r\n") + "\r\n");
  try {
    executer("powershell.exe", [
      "-NoProfile",
      "-ExecutionPolicy",
      "Bypass",
      "-File",
      fichier,
    ]);
  } finally {
    fs.rmSync(fichier, { force: true });
  }
  return true;
}

function verifier() {
  dire("== contrôle : installation silencieuse, empreinte, désinstallation ==");
  fs.rmSync(dossierEssai, { recursive: true, force: true });
  fs.rmSync(dossierSauvegarde, { recursive: true, force: true });
  fs.mkdirSync(dossierSauvegarde, { recursive: true });

  const script = path.join(os.tmpdir(), "fonds-installeur-verif.ps1");
  const raccourci = "Microsoft\\Windows\\Start Menu\\Programs\\" + produit + ".lnk";
  // NSIS nomme la clé d'après le produit, pas d'après l'identifiant Tauri.
  const registre = `HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\${produit}`;
  const cle = `HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\${produit}`;

  // L'installation d'essai porte le même nom de produit : elle écrase la clé de
  // désinstallation et le raccourci d'une éventuelle installation réelle, puis
  // sa propre désinstallation les efface. On les met de côté, et la
  // restauration vit dans un `finally` : elle a lieu même si une étape du
  // contrôle échoue en cours de route. Une erreur est rapportée par la mesure
  // `erreur`, après restauration, plutôt que par un arrêt immédiat.
  fs.writeFileSync(
    script,
    [
      "$ErrorActionPreference = 'Stop'",
      `$installeur = ${ps(installeur)}`,
      `$dossier = ${ps(dossierEssai)}`,
      `$raccourci = Join-Path $env:APPDATA ${ps(raccourci)}`,
      `$cle = ${ps(cle)}`,
      `$registre = ${ps(registre)}`,
      `$export = ${ps(sauvegardeCle)}`,
      `$copie = ${ps(sauvegardeRaccourci)}`,
      "$shell = New-Object -ComObject WScript.Shell",
      "$cleAvant = Test-Path -LiteralPath $cle",
      "$raccourciAvant = Test-Path -LiteralPath $raccourci",
      "$cibleAvant = ''",
      "if ($cleAvant) { & reg.exe export $registre $export /y | Out-Null }",
      "if ($raccourciAvant) {",
      "  Copy-Item -LiteralPath $raccourci -Destination $copie -Force",
      "  $cibleAvant = $shell.CreateShortcut($raccourci).TargetPath",
      "}",
      '"cle-avant=" + $cleAvant',
      '"raccourci-avant=" + $raccourciAvant',
      "$erreur = ''",
      "try {",
      "  $p = Start-Process -FilePath $installeur -ArgumentList @('/S', ('/D=' + $dossier)) -Wait -PassThru",
      '"installation=" + $p.ExitCode',
      "  $chemin = Join-Path $dossier 'fonds-app.exe'",
      '"exe-installe=" + (Test-Path -LiteralPath $chemin)',
      '"raccourci-cree=" + (Test-Path -LiteralPath $raccourci)',
      '"empreinte=" + (Get-FileHash -LiteralPath $chemin -Algorithm SHA256).Hash.ToLower()',
      "  Start-Process -FilePath (Join-Path $dossier 'uninstall.exe') -ArgumentList '/S' -Wait | Out-Null",
      "  Start-Sleep -Seconds 10",
      '"dossier-apres=" + (Test-Path -LiteralPath $dossier)',
      '"raccourci-apres=" + (Test-Path -LiteralPath $raccourci)',
      '"cle-apres=" + (Test-Path -LiteralPath $cle)',
      "} catch {",
      "  $erreur = $_.Exception.Message -replace '[\\r\\n]+', ' '",
      '"erreur=" + $erreur',
      "} finally {",
      "  if ($cleAvant) { & reg.exe import $export | Out-Null }",
      "  if ($raccourciAvant) { Copy-Item -LiteralPath $copie -Destination $raccourci -Force }",
      "  $cibleApres = ''",
      "  if (Test-Path -LiteralPath $raccourci) { $cibleApres = $shell.CreateShortcut($raccourci).TargetPath }",
      '"cle-restauree=" + (Test-Path -LiteralPath $cle)',
      '"raccourci-restaure=" + (Test-Path -LiteralPath $raccourci)',
      '"raccourci-cible-avant=" + $cibleAvant',
      '"raccourci-cible-apres=" + $cibleApres',
      "}",
    ].join("\r\n") + "\r\n",
  );

  let sortie;
  try {
    const r = executer("powershell.exe", [
      "-NoProfile",
      "-ExecutionPolicy",
      "Bypass",
      "-File",
      script,
    ]);
    if (r.code !== 0) {
      echouer(`contrôle interrompu (code ${r.code}) :\n${finDeJournal(r.sortie)}`);
    }
    sortie = r.sortie;
  } finally {
    fs.rmSync(script, { force: true });
  }

  const mesures = {};
  for (const ligne of sortie.split(/\r?\n/)) {
    const m = ligne.match(/^([a-z-]+)=(.*)$/);
    if (m) mesures[m[1]] = m[2].trim();
  }

  // Le script PowerShell restaure dans son `finally`. S'il ne l'a pas atteint
  // (arrêt brutal), la sauvegarde est encore là : on remet tout depuis elle.
  if (mesures["cle-restauree"] === undefined) {
    restaurerInstallationReelle();
  }
  if (mesures.erreur !== undefined) {
    echouer(
      `contrôle en échec — ${mesures.erreur} ; sauvegarde conservée dans ${dossierSauvegarde}`,
    );
  }

  const attendus = [
    ["installation", "0", "l'installation silencieuse a échoué"],
    ["exe-installe", "True", "fonds-app.exe installé manquant"],
    ["raccourci-cree", "True", "raccourci du menu Démarrer manquant"],
    ["dossier-apres", "False", "le dossier d'installation survit à la désinstallation"],
    ["raccourci-apres", "False", "le raccourci survit à la désinstallation"],
    ["cle-apres", "False", "la clé de désinstallation survit"],
    [
      "cle-restauree",
      mesures["cle-avant"],
      "la clé de désinstallation de l'installation réelle n'a pas été restaurée",
    ],
    [
      "raccourci-restaure",
      mesures["raccourci-avant"],
      "le raccourci de l'installation réelle n'a pas été restauré",
    ],
  ];
  if (mesures["raccourci-avant"] === "True") {
    attendus.push([
      "raccourci-cible-apres",
      mesures["raccourci-cible-avant"],
      "le raccourci restauré ne pointe plus vers l'application installée",
    ]);
  }
  const echecs = attendus.filter(
    ([cleMesure, valeur]) => mesures[cleMesure] !== valeur,
  );
  if (echecs.length > 0) {
    echouer(
      `contrôle de l'installeur : ${echecs
        .map(([cleMesure, , quoi]) => quoi)
        .join(", ")} (mesures : ${JSON.stringify(mesures)}).`,
    );
  }

  const reference = empreinte(exe);
  if (mesures.empreinte !== reference) {
    echouer(
      `l'exécutable installé diffère de target/release/fonds-app.exe (${mesures.empreinte} au lieu de ${reference}).`,
    );
  }
  fs.rmSync(dossierEssai, { recursive: true, force: true });
  fs.rmSync(dossierSauvegarde, { recursive: true, force: true });
  dire(`empreinte de l'exécutable installé identique : ${reference.slice(0, 12)}…`);
  if (mesures["cle-avant"] === "True" || mesures["raccourci-avant"] === "True") {
    dire("installation réelle présente : clé et raccourci sauvegardés puis restaurés.");
  }
}

/* -------------------------------- enfant ------------------------------- */

try {
  verifierExeLibre();
  const vcvars = trouverVcvars();
  const dejaEmpaquete = lancerBuild(vcvars);
  if (!dejaEmpaquete) {
    corrigerUtils();
    empaqueter();
  }
  verifier();
  const octets = fs.statSync(installeur).size;
  dire(
    `installeur : OK — ${path.relative(racine, installeur)} (${octets} octets, ${empreinte(installeur).slice(0, 12)}…)`,
  );
} catch (erreur) {
  // Dernier filet : si le contrôle s'est arrêté avant sa restauration, la
  // sauvegarde est encore sur disque et on remet la clé et le raccourci ici.
  const restauree = restaurerInstallationReelle();
  console.error(
    `installeur : ÉCHEC — ${erreur.message}` +
      (restauree
        ? `\nClé et raccourci de l'installation réelle restaurés depuis ${dossierSauvegarde}.`
        : ""),
  );
  process.exitCode = 1;
}
