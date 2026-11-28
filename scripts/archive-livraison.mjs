//! Régénère l'archive de livraison « poste-neuf » : installeur, base réelle et
//! mode d'emploi.
//!
//!     node scripts/archive-livraison.mjs [--base <cotisations_v2.db>]
//!
//! 1. refuse de travailler si `fonds-app.exe` tourne, ou si le journal SQLite
//!    (`-wal`) de la base contient encore des écritures non reportées ;
//! 2. copie l'installeur et la base dans `%TEMP%` et vérifie que la copie de la
//!    base a exactement la même empreinte SHA-256 que l'originale ;
//! 3. écrit le `LISEZ-MOI.txt` (procédure d'installation, report des données,
//!    empreintes) ;
//! 4. compresse le tout dans le dossier frère du dépôt
//!    (`../Fond-Entraide-livraison`, hors du dépôt).
//!
//! La base est celle de l'installation réelle sur ce poste
//! (`D:\Applications\<produit>\cotisations_v2.db`) ; `--base` impose un autre
//! fichier. Uniquement des outils livrés avec Windows (`tasklist`, `tar`) :
//! ni PowerShell ni dépendance npm. L'archive vit hors du dépôt — ni
//! `cargo clean` ni `git clean -xdf` ne l'atteignent — et n'est jamais commitée.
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

const nomBase = "cotisations_v2.db";
const processus = "fonds-app";
const installeur = path.join(
  racine,
  "target",
  "release",
  "bundle",
  "nsis",
  `${produit}_${version}_x64-setup.exe`,
);
// Dossier frère du dépôt : `cargo clean` et `git clean -xdf` ne l'effacent pas.
const dossierLivraison = path.resolve(
  racine,
  "..",
  `${path.basename(racine)}-livraison`,
);
const archive = path.join(dossierLivraison, "Fonds-Entraide-poste-neuf.zip");
const dossierTravail = path.join(os.tmpdir(), "fonds-livraison");
const tar = path.join(process.env.SystemRoot ?? "C:\\Windows", "System32", "tar.exe");

const dire = (message) => console.log(message);
const echouer = (message) => {
  throw new Error(message);
};

function executer(programme, arguments_) {
  const r = spawnSync(programme, arguments_, {
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  if (r.error) echouer(`${programme} : ${r.error.message}`);
  return { code: r.status, sortie: `${r.stdout ?? ""}${r.stderr ?? ""}` };
}

const empreinte = (fichier) =>
  createHash("sha256").update(fs.readFileSync(fichier)).digest("hex");

/* ------------------------------ contrôles ------------------------------ */

function verifierAppFermee() {
  // `tasklist /FO CSV /NH` n'écrit une ligne commençant par un guillemet que
  // pour un processus réel ; sinon il affiche un message d'information.
  const { sortie } = executer("tasklist", [
    "/FI",
    `IMAGENAME eq ${processus}.exe`,
    "/FO",
    "CSV",
    "/NH",
  ]);
  if (sortie.split(/\r?\n/).some((ligne) => ligne.startsWith('"'))) {
    echouer(`${processus}.exe tourne : fermez l'application avant de copier la base.`);
  }
}

/* ------------------------------- livraison ----------------------------- */

function lirezMoi(hachageInstalleur, hachageBase) {
  return [
    "FONDS D'ENTRAIDE — installation sur un nouveau poste",
    "====================================================",
    "",
    "Contenu de cette archive",
    "------------------------",
    `1. ${path.basename(installeur)}   l'application (Windows 10/11 64 bits)`,
    `2. ${nomBase}                      votre base réelle (à copier, voir plus bas)`,
    "3. LISEZ-MOI.txt                          ce fichier",
    "",
    "Installation",
    "------------",
    "1. Copiez l'archive sur le nouveau poste et décompressez-la.",
    `2. Double-cliquez sur ${path.basename(installeur)}.`,
    "   - Aucun droit administrateur n'est demandé : installation pour votre compte.",
    "   - Windows peut afficher « Windows a protégé votre PC » : cliquez sur",
    "     Informations complémentaires, puis « Exécuter quand même » (l'installeur",
    "     n'est pas signé).",
    "   - WebView2 est fourni avec Windows 11 et les Windows 10 à jour ; sinon",
    "     l'installeur le télécharge (connexion Internet nécessaire).",
    "   - Le dossier d'installation peut être changé, par exemple",
    `     D:\\Applications\\${produit}.`,
    "3. Démarrez « Fonds d'Entraide » depuis le menu Démarrer, puis fermez-le.",
    "",
    "Reporter les données",
    "--------------------",
    "L'application ne crée pas de base toute seule : sans fichier, elle affiche",
    `« Base introuvable ». Fermez l'application, puis déposez ${nomBase} :`,
    `  - soit dans %APPDATA%\\${conf.identifier}\\${nomBase} (recommandé : ce`,
    "    dossier survit à une désinstallation) ;",
    "  - soit à côté de fonds-app.exe, dans le dossier d'installation (recherché en",
    "    premier, mais effacé si l'on désinstalle).",
    "Relancez : le tableau doit réafficher vos membres et vos reçus.",
    "",
    "Le dossier sauvegardes n'est pas inclus. Sur le nouveau poste, ouvrez",
    "Sauvegardes puis « Sauvegarder maintenant » pour en créer une.",
    "",
    "Mises à jour",
    "------------",
    "Relancez simplement un installeur plus récent : même identifiant, même entrée de",
    "désinstallation, les données ne sont pas touchées.",
    "",
    "Confidentialité",
    "---------------",
    "Cette archive contient des données nominatives réelles. Ne la déposez pas dans",
    "le dépôt Git, ne la partagez pas, effacez-la après l'installation.",
    "",
    "Empreintes (SHA-256)",
    "--------------------",
    `${hachageInstalleur}  ${path.basename(installeur)}`,
    `${hachageBase}  ${nomBase}`,
    "",
    `Archive régénérée le ${new Date().toLocaleDateString("fr-FR")} par`,
    "scripts/archive-livraison.mjs.",
    "",
  ].join("\r\n");
}

/* --------------------------------- main -------------------------------- */

function main() {
  dire(`== archive de livraison : ${produit} ${version} ==`);
  verifierAppFermee();

  if (!fs.existsSync(installeur)) {
    echouer(
      `installeur absent : ${installeur} — lancez d'abord node scripts/installeur.mjs.`,
    );
  }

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
  dire(`base réelle : ${base}`);

  fs.rmSync(dossierTravail, { recursive: true, force: true });
  fs.mkdirSync(dossierTravail, { recursive: true });
  fs.mkdirSync(dossierLivraison, { recursive: true });

  try {
    const noms = [path.basename(installeur), nomBase, "LISEZ-MOI.txt"];
    fs.copyFileSync(installeur, path.join(dossierTravail, noms[0]));
    fs.copyFileSync(base, path.join(dossierTravail, nomBase));

    // La base est la seule pièce irremplaçable : la copie doit être identique
    // à l'octet près, sinon l'archive est refusée.
    const hachageBase = empreinte(base);
    if (empreinte(path.join(dossierTravail, nomBase)) !== hachageBase) {
      echouer("copie de la base infidèle : archive annulée.");
    }
    dire(`copie de la base vérifiée : ${hachageBase.slice(0, 12)}…`);

    const hachageInstalleur = empreinte(path.join(dossierTravail, noms[0]));
    fs.writeFileSync(
      path.join(dossierTravail, noms[2]),
      lirezMoi(hachageInstalleur, hachageBase),
      "utf8",
    );

    fs.rmSync(archive, { force: true });
    const { code, sortie } = executer(tar, [
      "-a",
      "-c",
      "-f",
      archive,
      "-C",
      dossierTravail,
      ...noms,
    ]);
    if (code !== 0) echouer(`compression impossible (code ${code}) : ${sortie.trim()}`);

    dire(`archive écrite : ${archive} (${fs.statSync(archive).size} octets)`);
    dire(`empreinte : ${empreinte(archive)}`);
    dire(
      "hors du dépôt : ni cargo clean ni git clean -xdf ne l'effacent.",
    );
  } finally {
    // Rien de nominatif ne doit rester en clair dans %TEMP%.
    fs.rmSync(dossierTravail, { recursive: true, force: true });
  }
}

try {
  main();
  dire("archive-livraison : OK");
} catch (erreur) {
  console.error(`archive-livraison : ÉCHEC — ${erreur.message}`);
  process.exitCode = 1;
}
