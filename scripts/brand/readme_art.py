#!/usr/bin/env python3
"""Draw the README's illustrations into docs/assets/readme/.

    python3 -m venv <dir> && <dir>/bin/pip install fonttools brotli
    <dir>/bin/python scripts/brand/readme_art.py

GitHub shows an SVG through <img>: no page styles, no fonts, no scripts. So
every letter is written as an outline of the brand fonts, and the only motion
is CSS inside the file. The picture is finished before the motion starts, and
stays finished without it (prefers-reduced-motion). The games are invented.
"""
from pathlib import Path

from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont

REPO = Path(__file__).resolve().parents[2]
OUT = REPO / "docs" / "assets" / "readme"
FONTS = REPO / "src" / "assets" / "fonts"

MANILA, MANILA_INK, PAPER, INK = "#e6c171", "#2a2111", "#fbfbf9", "#1b1e1b"
THEMES = {
    "light": dict(wall="#0e5e6f", text="#f7faf8", shell=PAPER, key="#0e5e6f",
                  still="#f2f3ef", dash="#787f76"),
    "dark": dict(wall="#0a262c", text="#eceeea", shell="#d9dcd6", key="#0e5e6f",
                 still="#1a1e1d", dash="#79817e"),
}
WORDS = {
    "en": dict(wide=["Every ROM", "gets its", "cover."],
               phone=["Every ROM", "gets its cover."],
               games="My games", tally=" of 6 with a cover",
               button="Download for free", film=["Watch the", "video"]),
    "es": dict(wide=["Cada ROM,", "con su", "portada."],
               phone=["Cada ROM,", "con su portada."],
               games="Mis juegos", tally=" de 6 con portada",
               button="Descargar gratis", film=["Ver el", "video"]),
}


class Face:
    def __init__(self, file, **axes):
        self.font = TTFont(FONTS / file)
        self.glyphs = self.font.getGlyphSet(location=axes)
        self.cmap = self.font.getBestCmap()
        self.upm = self.font["head"].unitsPerEm

    def width(self, text, size, track=0.0):
        units = sum(self.glyphs[self.cmap[ord(c)]].width for c in text)
        return units * size / self.upm + track * size * (len(text) - 1)

    def path(self, text, x, y, size, track=0.0, fit=None, anchor="start"):
        """Path data of one line; `fit` stretches it to that width."""
        width = self.width(text, size, track)
        k = fit / width if fit else 1
        if anchor == "end":
            x -= width * k
        elif anchor == "middle":
            x -= width * k / 2
        scale = size / self.upm
        digits = 2 if size < 10 else 1  # the cover names are drawn 30 wide
        pen = SVGPathPen(self.glyphs, ntos=lambda n: f"{round(n, digits):g}")
        for c in text:
            glyph = self.glyphs[self.cmap[ord(c)]]
            glyph.draw(TransformPen(pen, (scale * k, 0, 0, -scale, x, y)))
            x += (glyph.width * scale + track * size) * k
        return pen.getCommands()



DISPLAY = Face("archivo-variable.woff2", wght=800, wdth=75)
TAG = Face("archivo-variable.woff2", wght=600, wdth=100)
BODY = Face("atkinson-hyperlegible-next-variable.woff2", wght=600)
MONO = Face("atkinson-hyperlegible-mono-variable.woff2", wght=400)

# The covers of the website: ground, tone, key, name; 30 by 40.
COVERS = {
    "cometa": ("#23467f", "#3a66ab", "#f3efe2", "#f3efe2", "COMETA 88", 36.6,
               "M3 21a12 12 0 1 1 24 0a12 12 0 1 1-24 0z",
               "M3 18a9 9 0 1 1 18 0a9 9 0 1 1-18 0zM5.5 18a6.5 6.5 0 1 0 13 0a6.5 6.5 0 1 0-13 0z"
               "M8.5 18a3.5 3.5 0 1 1 7 0a3.5 3.5 0 1 1-7 0z"),
    "isla": ("#d9782f", "#eda355", "#fdf3dc", "#3d1a0c", "ISLA NORTE", 7.6,
             "M0 0h30v27H0z",
             "M10 27a8 8 0 0 1 16 0zM0 27h30v13H0zM0 30v1h30v-1zM0 33.5V35h30v-1.5z"),
    "rally": ("#b2362a", "#8a2219", "#fbeede", "#fbeede", "RALLY ROJO", 5.9,
              "M0 12L30 22v5L0 17zM0 21L30 31v4L0 25zM0 28L30 38v2H6L0 38z",
              "M0 6L30 16v6L0 12zM0 17L30 27v4L0 21zM0 26L30 36v2L0 28z"),
    "monte": ("#1f5a34", "#2f7a48", "#d5e8b4", "#f3efe2", "MONTE ALTO", 6.9,
              "M0 40L15 18L30 40z",
              "M0 20L15 11L30 20v4.5L15 15.5L0 24.5zM0 27.5L15 18.5L30 27.5V32L15 23L0 32z"),
    "torre": ("#0e5e6f", "#0a4552", "#e6c171", "#f3efe2", "TORRE SUR", 36.6,
              "M0 0h11v40H0z",
              "M13 25h14v3.5H13zM15 20.5h12V24H15zM13 17h14v2.5H13z"),
}
# Slot by slot: the file name, its cover, and when the cover drops in.
GAMES = [
    (["Cometa", "88.nes"], "cometa", None),
    (["Isla", "Norte", ".gba"], "isla", 0),
    (["Rally", "Rojo", ".sfc"], "rally", 3),
    (["Monte", "Alto", ".gb"], "monte", 1),
    (["Bruma", ".gb"], None, None),
    (["Torre", "Sur", ".nds"], "torre", 2),
]


def cover(name):
    ground, tone, key, ink, title, y, a, b = COVERS[name]
    return (f'<path fill="{ground}" d="M0 0h30v40H0z"/><path fill="{tone}" d="{a}"/>'
            f'<path fill="{key}" d="{b}"/>'
            f'<path fill="{ink}" d="{DISPLAY.path(title, 2.6, y, 5.5, fit=24.8)}"/>')


CYCLE, RUNS = 11.0, 3  # seconds of one round, and rounds before it rests


def pct(seconds):
    return f"{seconds / CYCLE * 100:.2f}%"


def motion():
    """Empty the slots, then drop each cover into its own."""
    css = []
    drops = [1.6 + 0.62 * i for i in range(4)]
    for i, t in enumerate(drops):
        css.append(
            f"@keyframes d{i}{{0%{{opacity:1;transform:none}}{pct(.4)}{{opacity:0;transform:none}}"
            f"{pct(t - .02)}{{opacity:0;transform:translateY(-34%) rotate(-7deg) scale(1.12);"
            f"animation-timing-function:cubic-bezier(.2,.9,.25,1)}}{pct(t + .2)}{{opacity:1}}"
            f"{pct(t + .56)},to{{opacity:1;transform:none}}}}")
    # The tally: 1 while the slots are empty, then one more with each cover.
    edges = [.4] + [t + .2 for t in drops]
    for n in range(1, 6):
        on, off = edges[n - 1], edges[n] if n < 5 else CYCLE
        if n == 5:
            css.append(f"@keyframes n5{{0%,{pct(.39)}{{opacity:1}}{pct(.4)},{pct(on - .01)}"
                       f"{{opacity:0}}{pct(on)},to{{opacity:1}}}}")
        else:
            css.append(f"@keyframes n{n}{{0%,{pct(on - .01)}{{opacity:0}}{pct(on)},"
                       f"{pct(off - .01)}{{opacity:1}}{pct(off)},to{{opacity:0}}}}")
    rules = "".join(f".d{i}{{animation-name:d{i}}}" for i in range(4))
    rules += "".join(f".n{n}{{animation-name:n{n}}}" for n in range(1, 6))
    return ("<style>.n{opacity:0}.n5{opacity:1}.d{transform-box:fill-box;transform-origin:center}"
            "@media (prefers-reduced-motion:no-preference){"
            f".d,.n{{animation-duration:{CYCLE:g}s;animation-delay:1.5s;"
            f"animation-iteration-count:{RUNS}}}{rules}}}" + "".join(css) + "</style>")


def wordmark(x, y, cap, text):
    """Mark, COVERLY and the ROMs tag, on one line."""
    k = cap * 1.9 / 480
    mark = (f'<g fill="{MANILA}" transform="translate({x - 165 * k + 14:.1f} {y - 771 * k + 6:.1f}) scale({k:.4f})">'
            '<rect x="165.8" y="311.9" width="300" height="400" rx="48" transform="rotate(12 465.8 711.9)"/>'
            '<rect x="568" y="327" width="246" height="348" rx="22" fill="none" '
            f'stroke="{MANILA}" stroke-width="56"/>'
            '<rect x="172" y="737" width="680" height="56" rx="28"/></g>')
    size = cap / .69
    x += 700 * k + 26
    w = DISPLAY.width("COVERLY", size, -.01)
    tag = size * .8
    tw = TAG.width("ROMs", tag)
    return (mark + f'<path fill="{text}" d="{DISPLAY.path("COVERLY", x, y, size, -.01)}"/>'
            f'<rect x="{x + w + 7:.1f}" y="{y - cap - 4:.1f}" width="{tw + tag * .5:.1f}" '
            f'height="{cap + 8:.1f}" rx="4" fill="{MANILA}"/>'
            f'<path fill="{MANILA_INK}" d="{TAG.path("ROMs", x + w + 7 + tag * .25, y - cap / 2 + tag * .345, tag)}"/>')


def console(x, y, w, bottom, theme, lang):
    """The handheld: a screen of six games, the pad and the four buttons."""
    t, words = THEMES[theme], WORDS[lang]
    pad, inner, gap = 20, 18, 14
    sx, sy, sw = x + pad, y + pad, w - 2 * pad
    cw = (sw - 2 * inner - 2 * gap) / 3
    ch = cw * 4 / 3
    top = sy + 52
    sh = 52 + 2 * ch + gap + inner
    out = [f'<path fill="{t["shell"]}" d="M{x} {bottom}V{y + 44}a44 44 0 0 1 44-44h{w - 88}'
           f'a44 44 0 0 1 44 44V{bottom}z"/>',
           f'<rect x="{sx}" y="{sy}" width="{sw}" height="{sh:.1f}" rx="18" fill="#121514"/>',
           f'<path fill="#eceeea" d="{BODY.path(words["games"], sx + inner, sy + 34, 20)}'
           f'{BODY.path(words["tally"], sx + sw - inner, sy + 34, 20, anchor="end")}"/>']
    dx = sx + sw - inner - BODY.width(words["tally"], 20)
    for n in range(1, 6):
        out.append(f'<path class="n n{n}" fill="#eceeea" d="{BODY.path(str(n), dx, sy + 34, 20, anchor="end")}"/>')
    for i, (lines, art, turn) in enumerate(GAMES):
        cx = sx + inner + (i % 3) * (cw + gap)
        cy = top + (i // 3) * (ch + gap)
        size = cw * .195
        first = cy + ch / 2 - (len(lines) - 1) * size * .62 + size * .3
        if turn is not None or art is None:
            out.append(f'<rect x="{cx + 1:.1f}" y="{cy + 1:.1f}" width="{cw - 2:.1f}" height="{ch - 2:.1f}" rx="3" '
                       'fill="none" stroke="#79817e" stroke-width="2" stroke-dasharray="7 5"/>')
            names = "".join(MONO.path(line, cx + cw * .13, first + j * size * 1.24, size)
                            for j, line in enumerate(lines))
            out.append(f'<path fill="#c6ccc8" d="{names}"/>')
        if art:
            cls = f' class="d d{turn}"' if turn is not None else ""
            out.append(f'<g transform="translate({cx:.1f} {cy:.1f}) scale({cw / 30:.4f})"><g{cls}>{cover(art)}</g></g>')
    k = .86 if w > 465 else .8
    ky = sy + sh + 60 * k + 12
    out.append(f'<path fill="{INK}" transform="translate({x + 38} {ky - 60 * k:.1f}) scale({k})" '
               'd="M44 4h32a4 4 0 0 1 4 4v32h32a4 4 0 0 1 4 4v32a4 4 0 0 1-4 4H80v32a4 4 0 0 1-4 4H44'
               'a4 4 0 0 1-4-4V80H8a4 4 0 0 1-4-4V44a4 4 0 0 1 4-4h32V8a4 4 0 0 1 4-4z"/>')
    out.append(f'<g fill="{INK}" transform="translate({x + w - 38 - 120 * k:.1f} {ky - 60 * k:.1f}) scale({k})">'
               '<circle cx="60" cy="22" r="17"/><circle cx="22" cy="60" r="17"/>'
               f'<circle cx="98" cy="60" r="17" fill="{t["key"]}"/><circle cx="60" cy="98" r="17"/></g>')
    return "".join(out)


def svg(w, h, body):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">'
            f"{body}</svg>\n")


def panel(w, h, fill, radius):
    return (f'<clipPath id="p"><rect width="{w}" height="{h}" rx="{radius}"/></clipPath>'
            f'<g clip-path="url(#p)"><path fill="{fill}" d="M0 0h{w}v{h}H0z"/>')


def headline(lines, x, y, size, fill):
    data = "".join(DISPLAY.path(line, x, y + i * size * .94, size, -.02)
                   for i, line in enumerate(lines))
    return f'<path fill="{fill}" d="{data}"/>'


def fit(lines, room, most):
    return min(most, *(room / DISPLAY.width(line, 1, -.02) for line in lines))


def hero(lang, theme):
    t, lines = THEMES[theme], WORDS[lang]["wide"]
    w, h = 1200, 600
    size = fit(lines, 560, 142)
    return svg(w, h, motion() + panel(w, h, t["wall"], 20)
               + wordmark(60, 92, 27, t["text"]) + headline(lines, 56, 268, size, t["text"])
               + console(676, 40, 468, h, theme, lang) + "</g>")


def hero_phone(lang):
    # One drawing for both themes: a width and a theme in one media query is
    # more than GitHub promises to honour.
    t, lines = THEMES["light"], WORDS[lang]["phone"]
    w, h = 600, 840
    size = fit(lines, 528, 100)
    return svg(w, h, motion() + panel(w, h, t["wall"], 24)
               + wordmark(36, 68, 25, t["text"]) + headline(lines, 34, 180, size, t["text"])
               + console(70, 306, 460, h, "light", lang) + "</g>")


def film(lang, theme):
    """The film's own frame of the empty shelves, with a slot to press."""
    t = THEMES[theme]
    w, h, sw, sh, gx = 1200, 460, 300, 400, 68
    x0, y0 = (w - sw) / 2, (h - sh) / 2
    out = [panel(w, h, t["still"], 20)]
    slots = []
    for col in range(-2, 3):
        if col not in (0, 1):
            slots.append((x0 + col * (sw + gx), y0))
    sides = "".join(f"M{x + 40:g} {y + 2.5:g}h{sw - 80}M{x + 40:g} {y + sh - 2.5:g}h{sw - 80}"
                    f"M{x + 2.5:g} {y + 40:g}v{sh - 80}M{x + sw - 2.5:g} {y + 40:g}v{sh - 80}"
                    for x, y in slots)
    corners = "".join(
        f"M{x:g} {y:g}h40v10h-30v30h-10zM{x + sw:g} {y:g}h-40v10h30v30h10z"
        f"M{x:g} {y + sh:g}h40v-10h-30v-30h-10zM{x + sw:g} {y + sh:g}h-40v-10h30v-30h10z"
        for x, y in slots)
    out.append(f'<path fill="none" stroke="{t["dash"]}" stroke-width="5" stroke-dasharray="11 9" d="{sides}"/>'
               f'<path fill="{t["dash"]}" d="{corners}"/>')
    # The blue cover the film has just put in its place.
    x, y = x0, y0
    blocks = "".join(f"M{x + a} {y + b}h50v50h-50z" for a, b in
                     ((60, 70), (125, 70), (190, 70), (125, 135), (60, 200)))
    out.append(f'<clipPath id="b"><rect x="{x}" y="{y}" width="{sw}" height="{sh}" rx="6"/></clipPath>'
               f'<g clip-path="url(#b)"><path fill="{PAPER}" d="M{x} {y}h{sw}v{sh}h-{sw}z"/>'
               f'<path fill="#c6cedd" d="M{x} {y}h150v{sh}h-150z"/>'
               f'<path fill="#335c97" d="{blocks}M{x + 30} {y + 300}h90v10h-90zM{x + 30} {y + 325}h160v30h-160z"/>'
               f'<path fill="{MANILA}" d="M{x + sw} {y}h-62l62 62z"/>'
               f'<path fill="#0e5e6f" d="M{x} {y + sh - 9}h{sw}v9h-{sw}z"/></g>'
               f'<rect x="{x}" y="{y}" width="{sw}" height="{sh}" rx="6" fill="none" stroke="{INK}" stroke-width="2.5"/>')
    x = x0 + sw + gx
    first, second = WORDS[lang]["film"]
    out.append(f'<rect x="{x}" y="{y}" width="{sw}" height="{sh}" rx="6" fill="{MANILA}"/>'
               f'<path fill="{MANILA_INK}" d="M{x + 28} {y + 40}v124l104-62z'
               f'{DISPLAY.path(first, x + 26, y + 270, 58, -.01)}{DISPLAY.path(second, x + 26, y + 324, 58, -.01)}'
               f'{BODY.path("1:21", x + 27, y + 370, 34)}"/>')
    return svg(w, h, "".join(out) + "</g>")


def button(lang):
    text = WORDS[lang]["button"]
    w = round(BODY.width(text, 20) + 56)
    return svg(w, 52, f'<rect width="{w}" height="52" rx="6" fill="{MANILA}"/>'
               f'<path fill="{MANILA_INK}" d="{BODY.path(text, 28, 33, 20)}"/>')


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    for lang in WORDS:
        files = {f"hero-{lang}-phone": hero_phone(lang), f"download-{lang}": button(lang)}
        for theme in THEMES:
            files[f"hero-{lang}-{theme}"] = hero(lang, theme)
            files[f"film-{lang}-{theme}"] = film(lang, theme)
        for name, text in files.items():
            (OUT / f"{name}.svg").write_text(text, encoding="utf-8")
            print(f"{name}.svg  {len(text) / 1024:.1f} KB")


if __name__ == "__main__":
    main()
