// Phoenix supporte-t-il la locale (fr-FR) ? Recherche des cles/strings de
// localisation et du fichier de locales embarque.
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

function dump(off, before, after, label = "") {
  const a = Math.max(0, off - before);
  const b = Math.min(buf.length, off + after);
  console.log(`\n=== ${label} @0x${off.toString(16)} ===`);
  console.log(printable(buf.toString("ascii", a, b)));
}

function findAll(needle, limit = 6) {
  const res = [];
  let from = 0;
  while (res.length < limit) {
    const i = buf.indexOf(Buffer.from(needle, "ascii"), from);
    if (i < 0) break;
    res.push(i);
    from = i + 1;
  }
  return res;
}

for (const n of ["fr-FR", "locale", "userLocale", "preferred_locale", "setLocale", "supportedLocales", "LANGUAGE", "lang="]) {
  const hits = findAll(n, 8);
  console.log(`\n########## "${n}" : ${hits.length} hit(s) ##########`);
  for (const h of hits.slice(0, 5)) dump(h, 180, 260, n);
}
