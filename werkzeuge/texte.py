#!/usr/bin/env python3
"""Gleicht die Sprachdateien (crates/nex-core/sprachen/*.po) mit dem Quelltext ab.

    werkzeuge/texte.py              trägt neue Texte mit leerem msgstr ein, wirft unbenutzte weg, zeigt die Lücken
    werkzeuge/texte.py --nur-sehen  ändert nichts; Code 1, wenn etwas fehlt oder übrig ist
    werkzeuge/texte.py --dazu X     übernimmt Übersetzungen aus X, eine JSON-Zeile je Text:
                                    {"q": "Ordner", "k": "Kontext", "u": "Folder"}, bei „Einzahl|Mehrzahl“ auch "u" mit |

Wie Texte im Quelltext stehen, sagt crates/nex-core/src/sprache.rs; derselbe Abgleich läuft dort als Test
(crates/nex-core/src/sprache/texte.rs).
"""
import json
import re
import sys
from pathlib import Path

WURZEL = Path(__file__).resolve().parent.parent / "crates"
LITERAL = r'"(?:[^"\\]|\\.)*"'
KETTE = rf'{LITERAL}(?:\s*\+\s*{LITERAL})*'
MUSTER = re.compile(rf'\bqsTr\(\s*(?P<q>{KETTE})(?:\s*,\s*(?P<k>{LITERAL}))?|'
                    rf'\b(?:t|tf|merk)!\(\s*(?P<r>{LITERAL})|\btk!\(\s*(?P<rk>{LITERAL})\s*,\s*(?P<rq>{LITERAL})|'
                    rf'\btn!\((?P<n>[^"]*?),\s*(?P<rn>{LITERAL})|'
                    rf'\bQCoreApplication::translate\(\s*""\s*,\s*(?P<c>{LITERAL})', re.S)
TASTEN = {"Strg", "Umschalt", "Entf", "Einfg", "Pos1", "Ende", "Leertaste", "Eingabe", "Rücktaste", "Links", "Rechts", "Hoch",
          "Runter", "Bild auf", "Bild ab", "Alt", "Esc", "Tab", "Meta"}


def text(kette):
    teile = []
    for lit in re.findall(LITERAL, kette, re.S):
        s = re.sub(r'\\\n\s*', '', lit[1:-1])
        s = re.sub(r'\\u\{?([0-9a-fA-F]{1,6})\}?', lambda m: chr(int(m[1], 16)), s)
        teile.append(re.sub(r'\\(.)', lambda m: {"n": "\n", "t": "\t"}.get(m[1], m[1]), s))
    return "".join(teile)


def ist_kuerzel(s):
    teile = [w for w in s.split("+") if w]
    if not s or not all(w in TASTEN or len(w) == 1 or re.fullmatch(r"F\d+", w) for w in teile):
        return False
    return "+" in s or s not in {"Links", "Rechts", "Hoch", "Runter", "Ende"}


def quelltext():
    """{(Kontext, Text): [Dateien]}, in der Reihenfolge der Dateien"""
    alle = {}
    for d in sorted([*WURZEL.glob("*/qml/*.qml"), *WURZEL.glob("*/src/*.rs"), *WURZEL.glob("nexplorer/cpp/*.cpp")]):
        s = d.read_text()
        if d.name == "sprache.rs":
            continue
        s = re.split(r'\n#\[cfg\(test\)\]\n(?:#\[.*\]\n)*(?:pub\(crate\) )?mod \w+ \{', s)[0]
        s = re.sub(r'(?m)^\s*//.*$', '', s)
        for m in MUSTER.finditer(s):
            q = text(m["q"] or m["r"] or m["rq"] or m["rn"] or m["c"])
            k = text(m["k"] or m["rk"] or '""')
            if ist_kuerzel(q):
                continue
            wo = alle.setdefault((k, q), [])
            if d.name not in wo:
                wo.append(d.name)
    return alle


# gettext kennt einen Eintrag am Text ohne die Mehrzahl. Gibt es die Einzahl schon (als eigenen Text oder mit anderer
# Mehrzahl), trägt der Eintrag diesen Zusatz am Kontext („Mehrzahl“, „Mehrzahl 2“, …); beim Lesen fällt er wieder weg
# (auch in crates/nex-core/src/sprache.rs).
MEHRZAHL = "Mehrzahl"


def lesen(datei):
    fertig, k, q, u, feld = {}, "", "", [], None
    for z in datei.read_text().splitlines() + ['msgid ""']:
        z = z.strip()
        if not z or z.startswith("#"):
            continue
        wort, rest = ("", z) if z.startswith('"') else z.split(" ", 1)
        if wort in ("msgctxt", "msgid") and isinstance(feld, int):
            if "|" in q:
                k = re.sub(rf"\s*{MEHRZAHL}( \d+)?$", "", k)
            fertig[(k, q)] = "|".join(u)
            k, q, u, feld = "", "", [], None
        if wort == "msgctxt":
            feld = "k"
        elif wort == "msgid":
            feld = "q"
        elif wort == "msgid_plural":
            feld, q = "q", q + "|"
        elif wort:
            feld = int(re.sub(r"\D", "", wort) or 0)
            u.append("")
        t = text(rest)
        if feld == "k":
            k += t
        elif feld == "q":
            q += t
        else:
            u[feld] += t
    return fertig


def zeile(wort, s):
    return wort + ' "' + s.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n").replace("\t", "\\t") + '"'


def schreiben(datei, texte, fertig):
    aus = [f'# nexplorer. Links (msgid) der deutsche Text aus dem Programm, darunter (msgstr) die Übersetzung.\n'
           '# {name}, {} und %1 stehen für Werte und müssen bleiben; ihre Reihenfolge darf sich ändern ({0}, {1}).\n'
           'msgid ""\nmsgstr ""\n' + f'"Language: {datei.stem}\\n"\n"Content-Type: text/plain; charset=UTF-8\\n"\n'
           '"Plural-Forms: nplurals=2; plural=(n != 1);\\n"\n']
    gesehen = {}
    for (k, q), wo in texte.items():
        z = ["#: " + " ".join(wo)]
        k_datei = k
        if "|" in q:
            eins = (k, q.split("|", 1)[0])
            nr = gesehen.get(eins, int(eins in texte))
            gesehen[eins] = nr + 1
            if nr:
                k_datei = f"{k} {MEHRZAHL}{f' {nr}' if nr > 1 else ''}".strip()
        if k_datei:
            z.append(zeile("msgctxt", k_datei))
        u = fertig.get((k, q), "")
        if "|" in q:
            eins, viele = q.split("|", 1)
            u1, u2 = (u.split("|", 1) + [""])[:2]
            z += [zeile("msgid", eins), zeile("msgid_plural", viele), zeile("msgstr[0]", u1), zeile("msgstr[1]", u2)]
        else:
            z += [zeile("msgid", q), zeile("msgstr", u)]
        aus.append("\n".join(z) + "\n")
    datei.write_text("\n".join(aus))


def main():
    texte = quelltext()
    dazu = {}
    if "--dazu" in sys.argv:
        for d in sys.argv[sys.argv.index("--dazu") + 1:]:
            for nr, z in enumerate(Path(d).read_text().splitlines(), 1):
                if not z.strip():
                    continue
                e = json.loads(z)
                key = (e.get("k", ""), e["q"])
                if key in dazu and dazu[key] != e["u"]:
                    print(f"uneins {key}: {dazu[key]!r} / {e['u']!r} ({Path(d).name}:{nr})")
                dazu.setdefault(key, e["u"])
                if key not in texte:
                    print(f"nicht im Quelltext ({Path(d).name}:{nr}): {key}")
    code = 0
    for datei in sorted((WURZEL / "nex-core/sprachen").glob("*.po")):
        fertig = lesen(datei)
        neu = {**dazu, **{s: u for s, u in fertig.items() if u.strip("|")}}
        fehlt = [s for s in texte if not neu.get(s, "").strip("|")]
        zuviel = [s for s in fertig if s not in texte and s != ("", "")]
        print(f"{datei.name}: {len(texte)} Texte, {len(fehlt)} ohne Übersetzung, {len(zuviel)} unbenutzt")
        if "--nur-sehen" in sys.argv:
            code |= bool(fehlt or zuviel)
        else:
            schreiben(datei, texte, neu)
        for k, q in fehlt[:40]:
            print("  fehlt:", (f"[{k}] " if k else "") + q[:110].replace("\n", "\\n"), "·", " ".join(texte[(k, q)]))
    return code


if __name__ == "__main__":
    sys.exit(main())
