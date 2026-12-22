// Holt die Lucide-Symbole, die nexplorer braucht, aus einem vorhandenen lucide-react (wie in den nex-Apps) und legt
// sie als SVG nach crates/nexplorer/symbole. Lucide steht unter der ISC-Lizenz (symbole/LIZENZ-lucide.txt).
//
//   node werkzeuge/symbole.mjs <pfad zu node_modules/lucide-react>

import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

const quelle = process.argv[2];
if (!quelle) {
  console.error("Aufruf: node werkzeuge/symbole.mjs <pfad zu node_modules/lucide-react>");
  process.exit(1);
}
const ziel = path.join(path.dirname(new URL(import.meta.url).pathname), "..", "crates", "nexplorer", "symbole");
const namen = fs.readFileSync(path.join(ziel, "liste.txt"), "utf8").split(/\s+/).filter(Boolean);

const attribute = obj => Object.entries(obj).filter(([k]) => k !== "key")
  .map(([k, v]) => `${k}="${String(v).replace(/"/g, "&quot;")}"`).join(" ");

for (const name of namen) {
  const datei = path.join(quelle, "dist", "esm", "icons", name + ".js");
  const text = fs.readFileSync(datei, "utf8");
  // Die Knoten stehen als Literal im Modul; ohne React laden, nur dieses Feld auswerten
  const feld = text.match(/const __iconNode = (\[[\s\S]*?\]);\n/)[1];
  const knoten = Function(`"use strict"; return (${feld});`)();
  const innen = knoten.map(([tag, a]) => `  <${tag} ${attribute(a)}/>`).join("\n");
  // Schwarz gezeichnet; die Oberfläche färbt die Symbole in der Textfarbe ein
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" `
    + `stroke="#000000" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">\n${innen}\n</svg>\n`;
  fs.writeFileSync(path.join(ziel, name + ".svg"), svg);
}
fs.copyFileSync(path.join(quelle, "LICENSE"), path.join(ziel, "LIZENZ-lucide.txt"));

const qrc = `<!DOCTYPE RCC>\n<RCC version="1.0">\n<qresource prefix="/symbole">\n`
  + namen.map(n => `    <file>${n}.svg</file>\n`).join("")
  // Der ganze Satz für frei gewählte Ordnersymbole (werkzeuge/lucide.mjs)
  + `    <file>lucide.txt</file>\n</qresource>\n</RCC>\n`;
fs.writeFileSync(path.join(ziel, "symbole.qrc"), qrc);
console.log(namen.length + " Symbole geschrieben");
