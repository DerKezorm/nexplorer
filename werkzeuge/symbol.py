# nexplorer-Zeichen: Ordner und Lupe als eine Linie im selben Farbverlauf, auf heller oder dunkler Kachel
import os
Z = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "crates", "nexplorer", "symbol")
HELL = dict(grund="#fff", rand="#3b6fd4", v1="#8fb2f0", v2="#3b6fd4", v3="#1d3f8a")
DUNKEL = dict(grund="#0c111b", rand="#6f97ea", v1="#d3e0fb", v2="#6f97ea", v3="#2f5bb8")
def css(p):
    return (f".grund{{fill:{p['grund']}}}.rand{{stroke:{p['rand']};stroke-opacity:.4}}.k{{stroke:{p['grund']}}}"
            f".v1{{stop-color:{p['v1']}}}.v2{{stop-color:{p['v2']}}}.v3{{stop-color:{p['v3']}}}")
def svg(stil, kommentar):
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" width="64" height="64" role="img" aria-label="nexplorer">
  <!-- {kommentar} Quelle: werkzeuge/symbol.py -->
  <style>{stil}</style>
  <defs><linearGradient id="g" gradientUnits="userSpaceOnUse" x1="10" y1="10" x2="54" y2="54"><stop offset="0" class="v1"/><stop offset=".5" class="v2"/><stop offset="1" class="v3"/></linearGradient></defs>
  <rect class="grund" x="2" y="2" width="60" height="60" rx="16"/>
  <rect class="rand" x="2.75" y="2.75" width="58.5" height="58.5" rx="15.3" fill="none" stroke-width="1.5"/>
  <path d="M10 22.5V45a5 5 0 0 0 5 5h25" fill="none" stroke="url(#g)" stroke-width="4.2" stroke-linecap="round"/>
  <path d="M10 22.5v-5a5 5 0 0 1 5-5h8.5l5 5H49a5 5 0 0 1 5 5v6" fill="none" stroke="url(#g)" stroke-width="4.2" stroke-linecap="round" stroke-linejoin="round"/>
  <circle class="k" cx="43" cy="40" r="8" fill="none" stroke-width="10"/>
  <circle cx="43" cy="40" r="8" fill="none" stroke="url(#g)" stroke-width="4.2"/>
  <path d="M49 46l5.5 5.5" stroke="url(#g)" stroke-width="4.6" stroke-linecap="round"/>
</svg>
'''
open(f"{Z}/nexplorer.svg", "w").write(svg(css(HELL) + "@media (prefers-color-scheme:dark){" + css(DUNKEL) + "}",
    "Ordner mit Lupe, helle Kachel; dunkel, wenn das System dunkel ist (für Browser)."))
open(f"{Z}/nexplorer-hell.svg", "w").write(svg(css(HELL), "Ordner mit Lupe auf heller Kachel, für helle Farbschemata."))
open(f"{Z}/nexplorer-dunkel.svg", "w").write(svg(css(DUNKEL), "Ordner mit Lupe auf dunkler Kachel, für dunkle Farbschemata."))
