//! Compose un installateur « clé en main » pour un poste client : un seul .exe
//! qui désinstalle une éventuelle version précédente, installe Fonds d'Entraide
//! et dépose la base fournie dans le profil Windows de l'utilisateur.
//!
//!     node scripts/installeur-client.mjs [--base <cotisations_v2.db>]
//!                                        [--sans-controle]
//!
//! 1. vérifie que l'application est fermée, que l'installeur générique est là
//!    (`target/release/bundle/nsis/…`) et que la base existe ;
//! 2. écrit un script NSIS dans `%TEMP%` qui embarque l'installeur et la base,
//!    puis le compile avec le `makensis` livré par Tauri ;
//! 3. éprouve une variante d'essai (`!define ESSAI`) : installation dans
//!    `%TEMP%`, base déposée dans un dossier de données temporaire, copies de
//!    sauvegarde des bases déjà présentes, désinstallation propre ; la clé et le
//!    raccourci de l'installation réelle sont exportés puis restaurés, y compris
//!    si le contrôle échoue — le raccourci seulement si sa cible existe encore,
//!    pour ne pas entretenir un lien mort (sortie : « restauré » ou « NON
//!    restauré : sa cible … n'existe plus ») ;
//! 4. écrit le .exe final hors du dépôt, dans le dossier frère
//!    `../Fond-Entraide-livraison`, avec son empreinte SHA-256, et la notice
//!    `LISEZ-MOI-installation-client.txt` à côté de lui — le dossier de
//!    livraison ne contient qu'un .exe, sans mode d'emploi pour autant.
//!
//! Ce que fait le .exe livré, dans l'ordre : fermeture de l'application si elle
//! tourne (fermeture douce, puis forcée), copie de la base de l'installation
//! précédente, désinstallation silencieuse de celle-ci, installation
//! silencieuse de la version embarquée, dépôt de la base dans
//! `%APPDATA%\bj.fonds.entraide\cotisations_v2.db` — toute base déjà là étant
//! conservée sous `<nom>.avant-installation` — puis proposition de lancer
//! l'application. Aucun droit administrateur n'est demandé.
//!
//! Le code de sortie vaut 1 dès qu'une étape échoue.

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
const identifiant = conf.identifier;
const binaire = "fonds-app";
const nomBase = "cotisations_v2.db";

const installeur = path.join(
  racine,
  "target",
  "release",
  "bundle",
  "nsis",
  `${produit}_${version}_x64-setup.exe`,
);
const exeApp = path.join(racine, "target", "release", `${binaire}.exe`);
const icone = path.join(racine, "src-tauri", "icons", "icon.ico");
const dossierLivraison = path.resolve(
  racine,
  "..",
  `${path.basename(racine)}-livraison`,
);
const livrable = path.join(
  dossierLivraison,
  "Fonds-Entraide-installation-client.exe",
);
const notice = path.join(
  dossierLivraison,
  "LISEZ-MOI-installation-client.txt",
);
const dossierTravail = path.join(os.tmpdir(), "fonds-client");
const dossierEssai = path.join(os.tmpdir(), "fonds-client-essai");
const racineRegistre = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall";
const cle = `${racineRegistre}\\${produit}`;
const cleEditeur = `HKCU\\Software\\${produit}`;
const raccourci = path.join(
  process.env.APPDATA ?? "",
  "Microsoft",
  "Windows",
  "Start Menu",
  "Programs",
  `${produit}.lnk`,
);
const makensis = path.join(
  process.env.LOCALAPPDATA ?? "",
  "tauri",
  "NSIS",
  "makensis.exe",
);

const dire = (message) => console.log(message);
const echouer = (message) => {
  throw new Error(message);
};
const attendre = (ms) =>
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);

function executer(programme, arguments_, options = {}) {
  const r = spawnSync(programme, arguments_, {
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
    windowsHide: true,
    ...options,
  });
  if (r.error) echouer(`${programme} : ${r.error.message}`);
  return { code: r.status, sortie: `${r.stdout ?? ""}${r.stderr ?? ""}` };
}

const empreinte = (fichier) =>
  createHash("sha256").update(fs.readFileSync(fichier)).digest("hex");

// Chaîne PowerShell entre guillemets simples, apostrophes doublées.
const ps = (texte) => `'${texte.replace(/'/g, "''")}'`;

/* ------------------------------- contrôles ------------------------------ */

function verifierEntrees() {
  if (!fs.existsSync(makensis)) {
    echouer(
      `makensis introuvable (${makensis}) : le CLI Tauri le télécharge au premier build.`,
    );
  }
  if (!fs.existsSync(installeur)) {
    echouer(
      `installeur absent : ${path.relative(racine, installeur)} — lancez d'abord node scripts/installeur.mjs.`,
    );
  }
  const { sortie } = executer("tasklist", [
    "/FI",
    `IMAGENAME eq ${binaire}.exe`,
    "/FO",
    "CSV",
    "/NH",
  ]);
  if (sortie.split(/\r?\n/).some((ligne) => ligne.startsWith('"'))) {
    echouer(`${binaire}.exe tourne : fermez l'application puis relancez.`);
  }
  if (/\s/.test(os.tmpdir())) {
    echouer(
      `chemin temporaire avec espace (${os.tmpdir()}) : l'essai silencieux ne saurait pas y installer.`,
    );
  }
}

function resoudreBase() {
  const option = process.argv.indexOf("--base");
  const base = path.resolve(
    option === -1
      ? path.join("D:\\Applications", produit, nomBase)
      : (process.argv[option + 1] ?? ""),
  );
  if (!fs.existsSync(base) || !fs.statSync(base).isFile()) {
    echouer(`base introuvable : ${base}`);
  }
  const journal = `${base}-wal`;
  if (fs.existsSync(journal) && fs.statSync(journal).size > 0) {
    echouer(
      `${path.basename(journal)} non vide : des écritures ne sont pas encore reportées dans la base. Fermez l'application puis relancez.`,
    );
  }
  return base;
}

/* -------------------------------- script NSIS ---------------------------- */

function scriptNsis({ sortie, base, essai }) {
  const lignes = [];
  const ecrire = (ligne) => lignes.push(ligne);
  const dossierInstallationEssai = `${dossierEssai}\\installation`;

  ecrire("Unicode true");
  ecrire('!include "MUI2.nsh"');
  ecrire('!include "LogicLib.nsh"');
  ecrire("");
  ecrire(`!define PRODUIT "${produit}"`);
  ecrire(`!define BINAIRE "${binaire}"`);
  ecrire(
    `!define CLE "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\${produit}"`,
  );
  ecrire("");
  if (essai) {
    ecrire("!define ESSAI");
    ecrire("");
  }
  ecrire(`Name "${produit} — installation"`);
  ecrire(`Caption "${produit} — installation"`);
  ecrire(`OutFile "${sortie}"`);
  ecrire("RequestExecutionLevel user");
  ecrire("SetCompressor /SOLID lzma");
  ecrire(`BrandingText "${produit}"`);
  ecrire("");
  ecrire(`VIProductVersion "${version}.0"`);
  ecrire(`VIAddVersionKey "ProductName" "${produit}"`);
  ecrire(
    'VIAddVersionKey "FileDescription" "Installation du Fonds d\'Entraide avec vos données"',
  );
  ecrire(`VIAddVersionKey "FileVersion" "${version}"`);
  ecrire('VIAddVersionKey "LegalCopyright" "© 2026 Fonds d\'Entraide"');
  ecrire("");
  ecrire(`!define MUI_ICON "${icone}"`);
  ecrire(`!define MUI_UNICON "${icone}"`);
  ecrire("!define MUI_ABORTWARNING");
  ecrire(`!define MUI_WELCOMEPAGE_TITLE "Installation du Fonds d'Entraide"`);
  ecrire(
    '!define MUI_WELCOMEPAGE_TEXT "Ce programme installe le Fonds d\'Entraide et dépose votre base de cotisations dans votre profil Windows.$\\r$\\n$\\r$\\nSi une version précédente est installée, elle est d\'abord désinstallée. Une base déjà présente est conservée en copie, sous un nom terminé par « .avant-installation ».$\\r$\\n$\\r$\\nAucun droit administrateur n\'est demandé. Cliquez sur Installer pour continuer."',
  );
  ecrire("!insertmacro MUI_PAGE_WELCOME");
  ecrire("!insertmacro MUI_PAGE_INSTFILES");
  ecrire('!define MUI_FINISHPAGE_RUN "$lancer"');
  ecrire('!define MUI_FINISHPAGE_RUN_TEXT "Lancer le Fonds d\'Entraide"');
  ecrire(
    '!define MUI_FINISHPAGE_TEXT "Le Fonds d\'Entraide est installé et votre base est en place.$\\r$\\n$\\r$\\nVos données vivent dans votre profil Windows : une désinstallation ne les efface pas."',
  );
  ecrire("!insertmacro MUI_PAGE_FINISH");
  ecrire('!insertmacro MUI_LANGUAGE "French"');
  ecrire("");
  ecrire("Var donnees");
  ecrire("Var lancer");
  ecrire("Var desinstalleur");
  ecrire("Var ancien");
  ecrire("Var code");
  ecrire("Var index");
  ecrire("");
  ecrire("Function .onInit");
  ecrire("!ifdef ESSAI");
  ecrire(`  StrCpy $donnees "$TEMP\\fonds-client-essai\\donnees"`);
  ecrire("!else");
  ecrire(`  StrCpy $donnees "$APPDATA\\${identifiant}"`);
  ecrire("!endif");
  ecrire("FunctionEnd");
  ecrire("");
  ecrire('Section "Installation" SEC_INSTALL');
  ecrire("  SetShellVarContext current");
  ecrire("");
  ecrire('  DetailPrint "Fermeture de l\'application si elle est ouverte…"');
  ecrire(`  nsExec::Exec '"$SYSDIR\\taskkill.exe" /IM ${binaire}.exe'`);
  ecrire("  Sleep 3000");
  ecrire(`  nsExec::Exec '"$SYSDIR\\taskkill.exe" /IM ${binaire}.exe /F'`);
  ecrire("  Sleep 1000");
  ecrire("");
  ecrire('  CreateDirectory "$donnees"');
  ecrire("");
  ecrire('  ReadRegStr $desinstalleur HKCU "${CLE}" "UninstallString"');
  ecrire('  ReadRegStr $ancien HKCU "${CLE}" "InstallLocation"');
  ecrire("  Call Depaqueter");
  ecrire('  ${If} $ancien != ""');
  ecrire('    ${If} ${FileExists} "$ancien\\' + nomBase + '"');
  ecrire(`      StrCpy $R0 "$ancien\\${nomBase}"`);
  ecrire("      Call SauvegarderBase");
  ecrire("    ${EndIf}");
  ecrire("  ${EndIf}");
  ecrire("");
  ecrire('  ${If} $desinstalleur != ""');
  ecrire('    DetailPrint "Désinstallation de la version précédente…"');
  ecrire("    ExecWait '$desinstalleur /S'");
  ecrire("    Sleep 5000");
  ecrire("  ${EndIf}");
  ecrire("");
  ecrire('  DetailPrint "Installation du Fonds d\'Entraide…"');
  ecrire("  InitPluginsDir");
  ecrire(`  File /oname=$PLUGINSDIR\\installation.exe "${installeur}"`);
  if (essai) {
    ecrire(
      `  ExecWait '"$PLUGINSDIR\\installation.exe" /S /D=${dossierInstallationEssai}' $code`,
    );
  } else {
    ecrire(`  ExecWait '"$PLUGINSDIR\\installation.exe" /S' $code`);
  }
  ecrire("  ${If} $code != 0");
  ecrire(
    '    MessageBox MB_ICONSTOP "L\'installation du Fonds d\'Entraide a échoué (code $code). Les données déjà présentes n\'ont pas été modifiées."',
  );
  ecrire("    Abort");
  ecrire("  ${EndIf}");
  ecrire("");
  ecrire('  ReadRegStr $lancer HKCU "${CLE}" "InstallLocation"');
  ecrire("  Call Depaqueter");
  if (essai) {
    ecrire(`  StrCpy $lancer "${dossierInstallationEssai}"`);
  }
  ecrire('  ${If} $lancer == ""');
  ecrire(`    StrCpy $lancer "$LOCALAPPDATA\\${produit}"`);
  ecrire("  ${EndIf}");
  ecrire('  ${IfNot} ${FileExists} "$lancer\\' + binaire + '.exe"');
  ecrire(
    '    MessageBox MB_ICONSTOP "L\'application ne se trouve pas dans $lancer après l\'installation. Signalez ce message."',
  );
  ecrire("    Abort");
  ecrire("  ${EndIf}");
  ecrire("");
  ecrire('  ${If} ${FileExists} "$donnees\\' + nomBase + '"');
  ecrire(`    StrCpy $R0 "$donnees\\${nomBase}"`);
  ecrire("    Call SauvegarderBase");
  ecrire("  ${EndIf}");
  ecrire(`  Delete "$donnees\\${nomBase}-wal"`);
  ecrire(`  Delete "$donnees\\${nomBase}-shm"`);
  ecrire("");
  ecrire('  SetOutPath "$donnees"');
  ecrire(`  File "${base}"`);
  ecrire(`  DetailPrint "Base déposée : $donnees\\${nomBase}"`);
  ecrire("SectionEnd");
  ecrire("");
  // L'installeur Tauri écrit `InstallLocation` entre guillemets : on dépouille
  // les chemins avant de s'en servir comme dossier.
  ecrire("Function Depaqueter");
  ecrire('  ${If} $ancien != ""');
  ecrire("    StrCpy $0 $ancien 1");
  ecrire('    ${If} $0 == \'"\'');
  ecrire('      StrCpy $ancien $ancien "" 1');
  ecrire("      StrCpy $ancien $ancien -1");
  ecrire("    ${EndIf}");
  ecrire("  ${EndIf}");
  ecrire('  ${If} $lancer != ""');
  ecrire("    StrCpy $0 $lancer 1");
  ecrire('    ${If} $0 == \'"\'');
  ecrire('      StrCpy $lancer $lancer "" 1');
  ecrire("      StrCpy $lancer $lancer -1");
  ecrire("    ${EndIf}");
  ecrire("  ${EndIf}");
  ecrire("FunctionEnd");
  ecrire("");
  // La base existante n'est jamais écrasée sans copie : le nom gagne un suffixe
  // numéroté quand une copie du même nom est déjà là.
  ecrire("Function SauvegarderBase");
  ecrire(`  StrCpy $R1 "$donnees\\${nomBase}.avant-installation"`);
  ecrire("  StrCpy $index 2");
  ecrire("  ${Do}");
  ecrire('    ${IfNot} ${FileExists} "$R1"');
  ecrire("      ${ExitDo}");
  ecrire("    ${EndIf}");
  ecrire(`    StrCpy $R1 "$donnees\\${nomBase}.avant-installation.$index"`);
  ecrire("    IntOp $index $index + 1");
  ecrire("    ${If} $index > 50");
  ecrire("      ${ExitDo}");
  ecrire("    ${EndIf}");
  ecrire("  ${Loop}");
  ecrire('  CopyFiles /SILENT "$R0" "$R1"');
  ecrire('  DetailPrint "Base existante conservée : $R1"');
  ecrire("FunctionEnd");
  ecrire("");

  // Le gabarit doit être en UTF-8 avec BOM : makensis lirait sinon la page de
  // codes du poste pour les accents.
  return "\uFEFF" + lignes.join("\r\n") + "\r\n";
}

function compiler(nsi, sortie) {
  fs.rmSync(sortie, { force: true });
  const { code, sortie: journal } = executer(makensis, ["/V2", nsi]);
  if (code !== 0 || !fs.existsSync(sortie)) {
    echouer(
      `makensis a échoué (code ${code}) :\n${journal.trim().split(/\r?\n/).slice(-15).join("\n")}`,
    );
  }
}

/* --------------------------------- notice -------------------------------- */

// La notice s'adresse à un lecteur qui ne connaît rien à l'informatique : elle
// double-clique, l'écran SmartScreen d'un installeur non signé, l'emplacement
// de la base et le sort d'une installation précédente. Comme le livrable, elle
// vit hors du dépôt.
function texteNotice() {
  return [
    "FONDS D'ENTRAIDE — installation sur un poste client",
    "===================================================",
    "",
    "1. Installation",
    "   Double-cliquez sur Fonds-Entraide-installation-client.exe.",
    "   - Aucun droit administrateur n'est demandé : l'application s'installe",
    "     pour votre compte Windows.",
    "   - Windows affichera peut-être « Windows a protégé votre PC » : cliquez",
    "     sur « Informations complémentaires », puis sur « Exécuter quand même ».",
    "     Ce message vient de ce que l'installeur n'est pas signé, pas du",
    "     fichier : rien n'est modifié en dehors de vos dossiers personnels.",
    "   - Si le Fonds d'Entraide est ouvert, l'installeur le ferme avant de",
    "     continuer.",
    "   - À la fin, laissez cochée la case « Lancer le Fonds d'Entraide », ou",
    "     lancez-le depuis le menu Démarrer.",
    "",
    "2. Vos données",
    `   La base de cotisations (${nomBase}) est déposée dans`,
    `   %APPDATA%\\${identifiant}\\${nomBase}.`,
    "   Ce dossier appartient à votre profil Windows : une désinstallation ne",
    "   l'efface pas, et vos membres comme vos versements restent en place.",
    "",
    "3. Si une version précédente est déjà installée",
    "   L'installeur la désinstalle d'abord, puis installe celle-ci ; le menu",
    "   Démarrer et la liste des applications pointent alors sur la nouvelle.",
    "   Une base déjà présente — dans votre profil ou dans l'ancien dossier —",
    `   est copiée avant tout remplacement sous ${nomBase}.avant-installation`,
    "   (puis .avant-installation.2, .3… si ce nom est déjà pris) : rien n'est",
    "   écrasé sans copie.",
    "",
    "4. Plus tard",
    "   Relancez simplement un .exe plus récent : même identifiant, mêmes",
    "   données. En cas de doute, l'application offre « Sauvegardes » puis",
    "   « Sauvegarder maintenant ».",
    "",
    "5. Confidentialité",
    "   Ce .exe contient des données nominatives réelles. Ne le déposez pas dans",
    "   un dépôt Git, ne le partagez pas, effacez-le une fois l'installation",
    "   faite.",
    "   Ce .exe est le seul fichier de données qui vous est remis : rien d'autre",
    "   n'accompagne l'installation.",
    "",
    "Empreinte (SHA-256)",
    "-------------------",
    `${empreinte(livrable)}  ${path.basename(livrable)}`,
    "",
    `Notice écrite le ${new Date().toLocaleDateString("fr-FR")} par`,
    "scripts/installeur-client.mjs, en même temps que le livrable.",
    "",
  ].join("\r\n");
}

function ecrireNotice() {
  fs.writeFileSync(notice, texteNotice(), "utf8");
  dire(`notice : ${notice}`);
}

/* ------------------------- sauvegarde de l'état réel --------------------- */

const etatReel = {
  cle: false,
  cleEditeur: false,
  raccourci: false,
  cibleRaccourci: "",
};
const dossierSauvegarde = path.join(os.tmpdir(), "fonds-client-sauvegarde");
const fichierCle = path.join(dossierSauvegarde, "cle.reg");
const fichierEditeur = path.join(dossierSauvegarde, "editeur.reg");
const fichierRaccourci = path.join(dossierSauvegarde, "raccourci.lnk");

// Cible d'un raccourci `.lnk` : le format binaire est pénible à lire à la main,
// et PowerShell est déjà là — comme dans `scripts/installeur.mjs`.
function cibleDuRaccourci(fichier) {
  const script = path.join(os.tmpdir(), "fonds-client-cible.ps1");
  fs.writeFileSync(
    script,
    [
      "$ErrorActionPreference = 'Stop'",
      `$lien = ${ps(fichier)}`,
      "(New-Object -ComObject WScript.Shell).CreateShortcut($lien).TargetPath",
    ].join("\r\n") + "\r\n",
  );
  try {
    const { code, sortie } = executer("powershell.exe", [
      "-NoProfile",
      "-ExecutionPolicy",
      "Bypass",
      "-File",
      script,
    ]);
    return code === 0 ? sortie.trim() : "";
  } finally {
    fs.rmSync(script, { force: true });
  }
}

function sauvegarderEtatReel() {
  fs.rmSync(dossierSauvegarde, { recursive: true, force: true });
  fs.mkdirSync(dossierSauvegarde, { recursive: true });
  etatReel.cle = executer("reg", ["query", cle]).code === 0;
  etatReel.cleEditeur = executer("reg", ["query", cleEditeur]).code === 0;
  if (etatReel.cle) executer("reg", ["export", cle, fichierCle, "/y"]);
  if (etatReel.cleEditeur) {
    executer("reg", ["export", cleEditeur, fichierEditeur, "/y"]);
  }
  etatReel.raccourci = fs.existsSync(raccourci);
  if (etatReel.raccourci) {
    fs.copyFileSync(raccourci, fichierRaccourci);
    etatReel.cibleRaccourci = cibleDuRaccourci(raccourci);
  }
}

// Remet l'installation réelle dans l'état sauvegardé : clé de désinstallation,
// clé de l'éditeur et raccourci. Une clé qui n'existait pas avant le contrôle
// est supprimée plutôt que laissée derrière. Le raccourci n'est remis que si sa
// cible existe encore : un `.lnk` vers un dossier d'essai effacé ne serait
// qu'un lien mort entretenu d'un contrôle à l'autre.
function restaurerEtatReel() {
  if (etatReel.cle) executer("reg", ["import", fichierCle]);
  else executer("reg", ["delete", cle, "/f"]);
  if (etatReel.cleEditeur) executer("reg", ["import", fichierEditeur]);
  else executer("reg", ["delete", cleEditeur, "/f"]);

  let messageRaccourci;
  if (!etatReel.raccourci) {
    if (fs.existsSync(raccourci)) fs.rmSync(raccourci, { force: true });
    messageRaccourci =
      "raccourci du menu Démarrer : aucun avant le contrôle, rien à restaurer";
  } else if (etatReel.cibleRaccourci && fs.existsSync(etatReel.cibleRaccourci)) {
    fs.copyFileSync(fichierRaccourci, raccourci);
    messageRaccourci = `raccourci du menu Démarrer restauré : ${
      etatReel.cibleRaccourci
    }`;
  } else {
    messageRaccourci = `raccourci du menu Démarrer NON restauré : sa cible ${
      etatReel.cibleRaccourci || "(illisible)"
    } n'existe plus`;
  }

  const { sortie } = executer("reg", ["query", cle, "/v", "InstallLocation"]);
  const emplacement =
    /InstallLocation\s+REG_SZ\s+"?([^"\r\n]+)"?/.exec(sortie)?.[1]?.trim() ?? "";
  return { emplacement, raccourci: messageRaccourci };
}

/* -------------------------------- contrôle ------------------------------- */

function preparerAncienneInstallation() {
  const ancienne = path.join(dossierEssai, "ancienne");
  const donnees = path.join(dossierEssai, "donnees");
  fs.rmSync(dossierEssai, { recursive: true, force: true });
  fs.mkdirSync(ancienne, { recursive: true });
  fs.mkdirSync(donnees, { recursive: true });
  fs.writeFileSync(
    path.join(ancienne, `${binaire}.exe`),
    "ancienne installation d'essai\n",
  );
  fs.writeFileSync(
    path.join(ancienne, nomBase),
    "base de l'ancienne installation\n",
  );
  fs.writeFileSync(
    path.join(donnees, nomBase),
    "base déjà présente dans le profil\n",
  );

  // Fausse entrée de désinstallation : elle pointe vers `reg.exe`, qui ne
  // touche à rien, pour que la désinstallation préalable soit réellement jouée
  // sans approcher l'installation réelle de ce poste.
  const valeurs = [
    ["DisplayName", produit],
    ["DisplayVersion", "0.0.9"],
    ["InstallLocation", ancienne],
    [
      "UninstallString",
      `"${path.join(process.env.SystemRoot ?? "C:\\Windows", "System32", "reg.exe")}"`,
    ],
  ];
  for (const [nom, valeur] of valeurs) {
    const { code } = executer("reg", [
      "add",
      cle,
      "/v",
      nom,
      "/t",
      "REG_SZ",
      "/d",
      valeur,
      "/f",
    ]);
    if (code !== 0) echouer(`impossible d'écrire la clé d'essai ${nom}`);
  }
  return { ancienne, donnees };
}

function controler(base) {
  const exeEssai = path.join(dossierTravail, "essai.exe");
  const nsiEssai = path.join(dossierTravail, "essai.nsi");
  fs.writeFileSync(
    nsiEssai,
    scriptNsis({ sortie: exeEssai, base, essai: true }),
    "utf8",
  );
  dire("== contrôle : compilation de la variante d'essai ==");
  compiler(nsiEssai, exeEssai);

  sauvegarderEtatReel();
  const { donnees } = preparerAncienneInstallation();
  const installation = path.join(dossierEssai, "installation");

  try {
    dire("== contrôle : installation silencieuse de la variante d'essai ==");
    const { code, sortie } = executer(exeEssai, ["/S"]);
    if (code !== 0) {
      echouer(
        `l'installateur d'essai a rendu ${code} :\n${sortie.trim().split(/\r?\n/).slice(-10).join("\n")}`,
      );
    }

    const exeInstalle = path.join(installation, `${binaire}.exe`);
    if (!fs.existsSync(exeInstalle)) {
      echouer(`application non installée dans ${installation}`);
    }
    const empreinteInstallee = empreinte(exeInstalle);
    if (empreinteInstallee !== empreinte(exeApp)) {
      echouer(
        `l'application installée diffère de target/release/${binaire}.exe (${empreinteInstallee} au lieu de ${empreinte(exeApp)}).`,
      );
    }

    const deposee = path.join(donnees, nomBase);
    if (!fs.existsSync(deposee)) echouer(`base non déposée dans ${donnees}`);
    if (empreinte(deposee) !== empreinte(base)) {
      echouer("la base déposée diffère de la base source.");
    }

    const copieAncienne = path.join(donnees, `${nomBase}.avant-installation`);
    const copieProfil = path.join(donnees, `${nomBase}.avant-installation.2`);
    if (!fs.existsSync(copieAncienne) || !fs.existsSync(copieProfil)) {
      echouer(
        "les copies des bases existantes manquent (ancienne installation ou profil).",
      );
    }
    if (
      fs.readFileSync(copieAncienne, "utf8").trim() !==
      "base de l'ancienne installation"
    ) {
      echouer("la copie de la base de l'ancienne installation est infidèle.");
    }
    if (
      fs.readFileSync(copieProfil, "utf8").trim() !==
      "base déjà présente dans le profil"
    ) {
      echouer("la copie de la base du profil est infidèle.");
    }

    dire(`application installée, empreinte ${empreinteInstallee.slice(0, 12)}…`);
    dire("base déposée à l'identique, bases existantes conservées en copie");

    dire("== contrôle : désinstallation de l'installation d'essai ==");
    const desinstalleur = path.join(installation, "uninstall.exe");
    if (!fs.existsSync(desinstalleur)) {
      echouer(`désinstalleur absent de ${installation}`);
    }
    executer(desinstalleur, ["/S"]);
    for (let essai = 0; essai < 20 && fs.existsSync(installation); essai += 1) {
      attendre(500);
    }
    if (fs.existsSync(installation)) {
      echouer(
        "le dossier de l'installation d'essai survit à la désinstallation.",
      );
    }
    dire("désinstallation d'essai propre");
  } finally {
    const restauree = restaurerEtatReel();
    dire(
      `clé de l'installation réelle restaurée : ${restauree.emplacement || "(absente)"}`,
    );
    dire(restauree.raccourci);
  }

  fs.rmSync(dossierEssai, { recursive: true, force: true });
  fs.rmSync(dossierSauvegarde, { recursive: true, force: true });
}

/* ---------------------------------- main -------------------------------- */

function main() {
  dire(`== installateur client : ${produit} ${version} ==`);
  verifierEntrees();
  const base = resoudreBase();
  dire(`base : ${base} (${empreinte(base).slice(0, 12)}…)`);

  fs.rmSync(dossierTravail, { recursive: true, force: true });
  fs.mkdirSync(dossierTravail, { recursive: true });
  fs.mkdirSync(dossierLivraison, { recursive: true });

  try {
    const nsi = path.join(dossierTravail, "client.nsi");
    fs.writeFileSync(
      nsi,
      scriptNsis({ sortie: livrable, base, essai: false }),
      "utf8",
    );
    dire("== compilation de l'installateur client ==");
    compiler(nsi, livrable);

    if (!process.argv.includes("--sans-controle")) controler(base);
    ecrireNotice();
  } finally {
    fs.rmSync(dossierTravail, { recursive: true, force: true });
  }

  dire(
    `installateur client : ${livrable} (${fs.statSync(livrable).size} octets, ${empreinte(livrable).slice(0, 12)}…)`,
  );
  dire("hors du dépôt : ni cargo clean ni git clean -xdf ne l'effacent.");
  dire("installateur-client : OK");
}

try {
  main();
} catch (erreur) {
  console.error(`installateur-client : ÉCHEC — ${erreur.message}`);
  process.exitCode = 1;
}
