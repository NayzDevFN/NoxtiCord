// Localise le JSON de theme built-in complet de Phoenix (racine "themes")
// et en analyse la structure : combien de themes, quels bases, format des
// couleurs. Sert a valider le patch in-place a longueur constante.
import fs from "node:fs";
import path from "node:path";

const exePath =
  process.argv[2] ||
  path.join(
    process.env.LOCALAPPDATA,
    "Discord",
    fs.readdirSync(path.join(process.env.LOCALAPPDATA, "Discord")).filter((d) => d.startsWith("phoenix-")).sort().pop(),
    "Discord.exe"
  );
const buf = fs.readFileSync(exePath);
const printable = (s) => s.replace(/[^\x20-\x7E]/g, ".");

// 1. Racines JSON candidates : '"themes": [' ou '{"themes"'.
for (const needle of ['"themes":[', '"themes": [', '{"themes"', "themes\\\":[", '"themes\\":']) {
  let from = 0;
  for (;;) {
    const i = buf.indexOf(Buffer.from(needle, "ascii"), from);
    if (i < 0) break;
    from = i + 1;
    console.log(`racine candidate "${needle}" @0x${i.toString(16)} : ${printable(buf.toString("ascii", Math.max(0, i - 120), i + 200))}\n`);
  }
}

// 2. Les entrees de theme : '"base": "..."' (dans le JSON).
const bases = [];
let from = 0;
for (;;) {
  const i = buf.indexOf(Buffer.from('"base":', "ascii"), from);
  if (i < 0) break;
  from = i + 1;
  bases.push(i);
}
console.log(`\n"base": occurrences = ${bases.length}`);
for (const b of bases) console.log(`  @0x${b.toString(16)} : ${printable(buf.toString("ascii", b - 150, b + 120))}`);

// 3. Combien de "#rrggbbaa" dans le voisinage de chaque "base" ?
//    (pour deduire l'etendue de chaque theme)
