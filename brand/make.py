# Pickup's logo set: writes the SVGs, with the lettering as outlines. Usage: make.py <font.woff2> <out folder>
import sys, pathlib
from fontTools.ttLib import TTFont
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen

T, C, B, L = "#F04A32", "#FFF4DF", "#2B1614", "#3F9A4B"
font = TTFont(sys.argv[1]); out = pathlib.Path(sys.argv[2]); out.mkdir(parents=True, exist_ok=True)
gs, cmap, upm = font.getGlyphSet(), font.getBestCmap(), font["head"].unitsPerEm

def text(s, x, y, size, fill, track=0.0):
    k, pen, at = size / upm, SVGPathPen(gs, ntos=lambda v: f"{v:.1f}"), x
    for ch in s:
        g = cmap[ord(ch)]
        gs[g].draw(TransformPen(pen, (k, 0, 0, -k, at, y)))
        at += gs[g].width * k + track * size
    return f'<path d="{pen.getCommands()}" fill="{fill}"/>', at - x - track * size

# The mark, in the icon's own 256 grid: a phone with a stem and a leaf where the notch is.
BODY = "M100 64H156A28 28 0 0 1 184 92V206A28 28 0 0 1 156 234H100A28 28 0 0 1 72 206V92A28 28 0 0 1 100 64ZM100 82A10 10 0 0 0 90 92V206A10 10 0 0 0 100 216H156A10 10 0 0 0 166 206V92A10 10 0 0 0 156 82H150V88A12 12 0 0 1 138 100H118A12 12 0 0 1 106 88V82Z"
LEAF = "M130 56C128 28 154 14 200 18C198 46 172 62 130 56Z"
def fruit(ink=B, screen=C, leaf=B, stem=40, flip=True, inside=""):
    m = 'transform="matrix(-1 0 0 1 256 0)" ' if flip else ""
    return (f'<rect x="80" y="72" width="96" height="152" rx="16" fill="{screen}"/>{inside}'
            f'<path fill-rule="evenodd" d="{BODY}" fill="{ink}"/>'
            f'<path d="M117 72V{stem}A11 11 0 0 1 139 {stem}V72Z" fill="{ink}"/><path {m}d="{LEAF}" fill="{leaf}"/>')
def put(x, y, k, art, turn=0):
    return f'<g transform="translate({x} {y}) scale({k}) rotate({turn} 128 40)">{art}</g>'
def save(name, w, h, body, bg=None):
    r = f'<rect width="{w}" height="{h}" fill="{bg}"/>' if bg else ""
    (out / f"{name}.svg").write_text(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">{r}{body}</svg>\n', encoding="utf-8")

# Square for a profile picture: X crops it to a circle, so everything sits inside one.
save("avatar", 800, 800, put(400 - 128 * 2.45, 400 - 126 * 2.45, 2.45, fruit()), T)

# Mark and name side by side, for light and dark pages.
for name, ink, screen in (("wordmark-light", B, C), ("wordmark-dark", C, T)):
    t, w = text("Pickup", 236, 206, 210, ink, -0.035)
    save(name, round(236 + w + 24), 256, put(-28, 0, 1, fruit(ink, screen, L)) + t)

# X header, 1500 x 500. The profile picture covers the lower left and phones trim the edges, so the
# hanging phones stay high and the words keep clear of both sides.
branch = f'<path d="M-20 50C240 26 420 64 720 46S1240 22 1520 52" fill="none" stroke="{B}" stroke-width="28" stroke-linecap="round"/>'
hang = [(190, 0.98, 3), (356, 1.12, -2), (528, 0.98, 2)]
trees = "".join(put(x - 128 * k, 52, k, fruit(stem=2), turn) for x, k, turn in hang)
t1, _ = text("Pickup", 706, 308, 196, C, -0.035)
t2, _ = text("Your iPhone, on your Windows PC.", 713, 402, 37, B, -0.005)
save("x-header", 1500, 500, branch + trees + t1 + t2, T)

# GitHub's social preview, 1280 x 640. Same margin on both sides; the words sit level with the phone.
t1, _ = text("Pickup", 548, 366, 178, C, -0.035)
t2, _ = text("Texts, calls and sign-in codes", 554, 440, 38, B, -0.005)
t3, _ = text("from your iPhone, on Windows.", 554, 490, 38, B, -0.005)
save("social-preview", 1280, 640, put(318 - 128 * 2.05, 320 - 126 * 2.05, 2.05, fruit()) + t1 + t2 + t3, T)
