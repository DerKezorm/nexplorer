// Legt den ganzen Lucide-Satz für frei gewählte Ordnersymbole nach crates/nexplorer/symbole/lucide.txt: je Zeile
// Name, Suchwörter (englisch aus Lucides tags.json, deutsch aus einer Wortliste wie in nexcanvas) und die Knoten des
// Symbols als SVG ohne Hülle. Lucide steht unter der ISC-Lizenz (symbole/LIZENZ-lucide.txt).
//
//   node werkzeuge/lucide.mjs <pfad zu node_modules/lucide-static> <deutsche Wörter (iconWordsDe.ts)>

import fs from "node:fs";
import path from "node:path";

const [quelle, deutsch] = process.argv.slice(2);
if (!quelle || !deutsch) {
  console.error("Aufruf: node werkzeuge/lucide.mjs <node_modules/lucide-static> <iconWordsDe.ts>");
  process.exit(1);
}
const ziel = path.join(path.dirname(new URL(import.meta.url).pathname), "..", "crates", "nexplorer", "symbole");
const knoten = JSON.parse(fs.readFileSync(path.join(quelle, "icon-nodes.json"), "utf8"));
const tags = JSON.parse(fs.readFileSync(path.join(quelle, "tags.json"), "utf8"));

// Das Objekt aus der TS-Datei: alles zwischen dem ersten „{“ nach „=“ und dem letzten „}“
const ts = fs.readFileSync(deutsch, "utf8");
const woerter = Function(`"use strict"; return (${ts.slice(ts.indexOf("{", ts.indexOf("=")), ts.lastIndexOf("}") + 1)});`)();

const attribute = obj => Object.entries(obj).filter(([k]) => k !== "key")
  .map(([k, v]) => `${k}="${String(v).replace(/"/g, "&quot;")}"`).join(" ");

const zeilen = [];
for (const name of Object.keys(knoten).sort()) {
  const englisch = new Set([...name.split("-"), ...(tags[name] || []).flatMap(t => t.toLowerCase().split(/\s+/))]);
  // Ein deutsches Wort passt, wenn eines seiner englischen Ziele im Namen steckt oder ein Suchwort ist
  const de = Object.entries(woerter)
    .filter(([, en]) => en.some(e => name === e || name.startsWith(e + "-") || (e.length >= 4 && name.includes(e)) || englisch.has(e)))
    .map(([w]) => w);
  const suche = [...new Set([...englisch, ...de])].filter(w => w && !/[\t\n]/.test(w)).join(" ");
  const svg = knoten[name].map(([tag, a]) => `<${tag} ${attribute(a)}/>`).join("");
  zeilen.push(`${name}\t${suche}\t${svg}`);
}
fs.writeFileSync(path.join(ziel, "lucide.txt"), zeilen.join("\n") + "\n");
fs.copyFileSync(path.join(quelle, "LICENSE"), path.join(ziel, "LIZENZ-lucide.txt"));
console.log(zeilen.length + " Symbole in lucide.txt");
