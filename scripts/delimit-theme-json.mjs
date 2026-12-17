// Delimite le JSON de theme built-in : debut, fin, liste des themes,
// format des couleurs (longueur constante requise pour le patch in-place).
import fs from "node:fs";
import path from "node:path";

// Premier argument non-option = chemin de l'exécutable (les drapeaux type
// --tokens sont ignorés ici).
const exeArg = process.argv.slice(2).find((a) => !a.startsWith("--"));
const exePath =
  exeArg ||
  path.join(
    process.env.LOCALAPPDATA,
    "Discord",
    fs.readdirSync(path.join(process.env.LOCALAPPDATA, "Discord")).filter((d) => d.startsWith("phoenix-")).sort().pop(),
    "Discord.exe"
  );
const buf = fs.readFileSync(exePath);
const printable = (s) => s.replace(/[^\x20-\x7E]/g, ".");

// Debut : le '{' qui precede "Discord"/"url"/"generated" — on remonte depuis
// la racine "themes" jusqu'a la premiere accolade ouverte du document.
const themesRoot = buf.indexOf(Buffer.from('"themes": [', "ascii"));
let start = themesRoot;
for (let i = themesRoot; i > themesRoot - 2000; i--) {
  if (buf[i] === 0x7b) { start = i; break; }
}
console.log(`debut JSON @0x${start.toString(16)}`);
console.log(printable(buf.toString("ascii", start, start + 300)));

// Fin : parcours avec compteur d'accolades (le JSON est dans .rdata, sans
// accolade dans les chaines ? les couleurs n'en ont pas, mais verifions en
// restant prudent : on s'arrete a la fermeture de l'objet racine).
let depth = 0;
let end = -1;
let inString = false;
let escape = false;
for (let i = start; i < start + 2_000_000 && i < buf.length; i++) {
  const c = buf[i];
  if (escape) { escape = false; continue; }
  if (c === 0x5c) { escape = true; continue; } // '\'
  if (c === 0x22) { inString = !inString; continue; } // '"'
  if (inString) continue;
  if (c === 0x7b) depth++;
  else if (c === 0x7d) { depth--; if (depth === 0) { end = i; break; } }
}
console.log(`\nfin JSON @0x${end.toString(16)}  taille=${end - start} octets`);
console.log(`suite: ${printable(buf.toString("ascii", end + 1, end + 200))}`);

// Themes presents : "id": "..." et "name": "..." dans le document.
const doc = buf.subarray(start, end + 1);
const text = doc.toString("ascii");
const ids = [...text.matchAll(/"id":\s*"([^"]+)"/g)].map((m) => m[1]);
const names = [...text.matchAll(/"name":\s*"([^"]+)"/g)].map((m) => m[1]);
const modes = [...text.matchAll(/"mode":\s*"([^"]+)"/g)].map((m) => m[1]);
console.log(`\nids   : ${ids.join(", ")}`);
console.log(`names : ${names.join(", ")}`);
console.log(`modes : ${modes.join(", ")}`);

// Formats de couleurs.
const colors = [...text.matchAll(/:\s*"([^"]*)"/g)].map((m) => m[1]).filter((v) => /^#[0-9a-fA-F]+$/.test(v));
const byLen = {};
for (const c of colors) byLen[c.length] = (byLen[c.length] || 0) + 1;
console.log(`\ncouleurs hex: ${colors.length}  longueurs: ${JSON.stringify(byLen)}`);
const uniqPrefix = [...new Set(colors.map((c) => c.slice(0, 1)))];
console.log(`prefixes: ${uniqPrefix.join(", ")}`);

// Ombres / high_contrast ?
console.log(`\n"shadows": ${text.includes('"shadows"')}  "high_contrast": ${text.includes('"high_contrast"')}  "base": ${text.includes('"base"')}`);
// Un echantillon de la fin du document :
console.log(`\nfin du doc: ${printable(text.slice(-400))}`);

// --tokens : liste les noms de jetons (cles "jeton": "#hex" du document),
// uniques et tries — c'est la reference pour ecrire un theme.json.
if (process.argv.includes("--tokens")) {
  const tokens = new Set();
  for (const m of text.matchAll(/"([a-z0-9_-]+)":\s*"#[0-9a-fA-F]{3,8}"/g)) tokens.add(m[1]);
  const list = [...tokens].sort();
  console.log(`\njetons uniques: ${list.length}`);
  for (const t of list) console.log(t);
}
