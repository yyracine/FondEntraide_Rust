//! Dessine l'icône de l'application et l'écrit dans les trois formats utiles :
//!
//! - `src-tauri/icons/icon.png` : 512 × 512, icône du bundle ;
//! - `src-tauri/icons/icon.ico` : 16, 24, 32, 48, 64, 128 et 256 px, icône
//!   Windows (exécutable, barre des tâches, raccourci) ;
//! - `ui/logo.svg` : la même marque en vectoriel, affichée dans l'en-tête.
//!
//! Aucune dépendance : le tracé est échantillonné à la main, le PNG est
//! encodé avec `zlib`. Relancer après toute modification du dessin :
//!
//!     node scripts/logo.mjs
//!
//! Le motif : un arbre à trois houppes sur une tuile sombre, aux couleurs de
//! l'interface (panneaux `#0b0d11`–`#1e2739`, accent or `#d9b25f`). Les trois
//! houppes reprennent la hiérarchie du registre — clan, grandes familles,
//! lignées, membres — et le tronc commun dit l'entraide.

import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";
import { fileURLToPath } from "node:url";

const ici = path.dirname(fileURLToPath(import.meta.url));
const racine = path.resolve(ici, "..");
const icones = path.join(racine, "src-tauri", "icons");

/* ------------------------------- dessin -------------------------------- */

// Coordonnées relatives : tout est exprimé dans un carré de côté 1.
const TUILE = { rayon: 0.234 };
const TRONC = { demiLargeur: 0.052, haut: 0.44, bas: 0.795 };
const HOUPPES = [
  { x: 0.5, y: 0.335, r: 0.152 },
  { x: 0.348, y: 0.478, r: 0.118 },
  { x: 0.652, y: 0.478, r: 0.118 },
];

const FOND_HAUT = [30, 39, 57]; // #1e2739
const FOND_BAS = [11, 13, 17]; // #0b0d11
const OR_HAUT = [242, 212, 146]; // #f2d492
const OR_BAS = [185, 142, 54]; // #b98e36

const melange = (a, b, t) => a.map((valeur, i) => valeur + (b[i] - valeur) * t);

/** Distance signée à un rectangle à coins arrondis, centré sur (cx, cy). */
function distanceBoite(x, y, cx, cy, demiL, demiH, rayon) {
  const dx = Math.abs(x - cx) - (demiL - rayon);
  const dy = Math.abs(y - cy) - (demiH - rayon);
  const dehors = Math.hypot(Math.max(dx, 0), Math.max(dy, 0));
  return dehors + Math.min(Math.max(dx, dy), 0) - rayon;
}

function dansTuile(x, y) {
  return distanceBoite(x, y, 0.5, 0.5, 0.5, 0.5, TUILE.rayon) <= 0;
}

function dansArbre(x, y) {
  if (
    distanceBoite(
      x,
      y,
      0.5,
      (TRONC.haut + TRONC.bas) / 2,
      TRONC.demiLargeur,
      (TRONC.bas - TRONC.haut) / 2,
      TRONC.demiLargeur,
    ) <= 0
  ) {
    return true;
  }
  return HOUPPES.some((houppe) => Math.hypot(x - houppe.x, y - houppe.y) <= houppe.r);
}

/** Rend l'icône en RGBA non prémultiplié, avec un sur-échantillonnage 4 × 4. */
function rendre(taille) {
  const pixels = Buffer.alloc(taille * taille * 4);
  const cotes = 4;
  const pas = 1 / (taille * cotes);

  for (let py = 0; py < taille; py++) {
    for (let px = 0; px < taille; px++) {
      let r = 0;
      let v = 0;
      let b = 0;
      let a = 0;

      for (let sy = 0; sy < cotes; sy++) {
        for (let sx = 0; sx < cotes; sx++) {
          const x = (px * cotes + sx + 0.5) * pas;
          const y = (py * cotes + sy + 0.5) * pas;

          if (!dansTuile(x, y)) continue;

          const fond = melange(FOND_HAUT, FOND_BAS, y);
          const or = melange(OR_HAUT, OR_BAS, Math.min(1, Math.max(0, (y - 0.18) / 0.62)));
          const couleur = dansArbre(x, y) ? or : fond;

          r += couleur[0];
          v += couleur[1];
          b += couleur[2];
          a += 255;
        }
      }

      const echantillons = cotes * cotes;
      const i = (py * taille + px) * 4;
      if (a > 0) {
        // Moyenne sur les seuls échantillons couverts : les bords restent nets.
        const couverts = a / 255;
        pixels[i] = Math.round(r / couverts);
        pixels[i + 1] = Math.round(v / couverts);
        pixels[i + 2] = Math.round(b / couverts);
      }
      pixels[i + 3] = Math.round(a / echantillons);
    }
  }

  return pixels;
}

/* --------------------------------- PNG --------------------------------- */

const TABLE_CRC = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    table[n] = c >>> 0;
  }
  return table;
})();

function crc32(donnees) {
  let c = 0xffffffff;
  for (const octet of donnees) c = TABLE_CRC[(c ^ octet) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function bloc(type, donnees) {
  const longueur = Buffer.alloc(4);
  longueur.writeUInt32BE(donnees.length, 0);
  const corps = Buffer.concat([Buffer.from(type, "ascii"), donnees]);
  const somme = Buffer.alloc(4);
  somme.writeUInt32BE(crc32(corps), 0);
  return Buffer.concat([longueur, corps, somme]);
}

function png(rgba, taille) {
  const entete = Buffer.alloc(13);
  entete.writeUInt32BE(taille, 0);
  entete.writeUInt32BE(taille, 4);
  entete[8] = 8; // 8 bits par canal
  entete[9] = 6; // RVBA

  const lignes = Buffer.alloc((taille * 4 + 1) * taille);
  for (let y = 0; y < taille; y++) {
    const depart = y * (taille * 4 + 1);
    lignes[depart] = 0; // pas de filtre : l'image est petite
    rgba.copy(lignes, depart + 1, y * taille * 4, (y + 1) * taille * 4);
  }

  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    bloc("IHDR", entete),
    bloc("IDAT", zlib.deflateSync(lignes, { level: 9 })),
    bloc("IEND", Buffer.alloc(0)),
  ]);
}

/* --------------------------------- ICO --------------------------------- */

/** Un ICO dont chaque taille est un PNG : format lu par Windows depuis Vista. */
function ico(images) {
  const entete = Buffer.alloc(6);
  entete.writeUInt16LE(0, 0);
  entete.writeUInt16LE(1, 2);
  entete.writeUInt16LE(images.length, 4);

  const reperes = Buffer.alloc(16 * images.length);
  let decalage = 6 + reperes.length;

  images.forEach(({ taille, donnees }, i) => {
    const base = i * 16;
    reperes[base] = taille >= 256 ? 0 : taille;
    reperes[base + 1] = taille >= 256 ? 0 : taille;
    reperes[base + 2] = 0;
    reperes[base + 3] = 0;
    reperes.writeUInt16LE(1, base + 4);
    reperes.writeUInt16LE(32, base + 6);
    reperes.writeUInt32LE(donnees.length, base + 8);
    reperes.writeUInt32LE(decalage, base + 12);
    decalage += donnees.length;
  });

  return Buffer.concat([entete, reperes, ...images.map((image) => image.donnees)]);
}

/* --------------------------------- SVG --------------------------------- */

const svg = `<?xml version="1.0" encoding="utf-8"?>
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" role="img" aria-label="Fonds d'Entraide">
  <defs>
    <linearGradient id="fond" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#1e2739" />
      <stop offset="1" stop-color="#0b0d11" />
    </linearGradient>
    <linearGradient id="or" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#f2d492" />
      <stop offset="1" stop-color="#b98e36" />
    </linearGradient>
  </defs>
  <rect width="512" height="512" rx="${Math.round(TUILE.rayon * 512)}" fill="url(#fond)" />
  <g fill="url(#or)">
    <rect x="${(0.5 - TRONC.demiLargeur) * 512}" y="${TRONC.haut * 512}" width="${TRONC.demiLargeur * 2 * 512}" height="${(TRONC.bas - TRONC.haut) * 512}" rx="${TRONC.demiLargeur * 512}" />
${HOUPPES.map(
  (houppe) =>
    `    <circle cx="${houppe.x * 512}" cy="${houppe.y * 512}" r="${houppe.r * 512}" />`,
).join("\n")}
  </g>
</svg>
`;

/* -------------------------------- sortie ------------------------------- */

fs.mkdirSync(icones, { recursive: true });

const grand = png(rendre(512), 512);
fs.writeFileSync(path.join(icones, "icon.png"), grand);

const tailles = [16, 24, 32, 48, 64, 128, 256];
const images = tailles.map((taille) => ({ taille, donnees: png(rendre(taille), taille) }));
fs.writeFileSync(path.join(icones, "icon.ico"), ico(images));

fs.writeFileSync(path.join(racine, "ui", "logo.svg"), svg, "utf8");

console.log(
  `icône : icon.png ${grand.length} o, icon.ico ${images.length} tailles ` +
    `(${tailles.join(", ")} px), ui/logo.svg`,
);
