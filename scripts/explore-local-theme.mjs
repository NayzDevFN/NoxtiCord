// Formats des prefs de theme locales de Phoenix :
//   desktop.appearance.local_theme / custom_theme / saved_custom_theme
// et le module saved_themes.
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

for (const n of [
  "desktop.appearance.local_theme",
  "desktop.appearance.custom_theme",
  "desktop.appearance.saved_custom_theme",
  "saved_themes",
  "sync_pick",
  "client_themes_editor",
  "ClientThemesEditor",
  "local_theme",
]) {
  const hits = findAll(n);
  console.log(`\n########## "${n}" : ${hits.length} hit(s) ##########`);
  for (const h of hits.slice(0, 4)) dump(h, 250, 350, n);
}
