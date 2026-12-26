#!/usr/bin/env python3
"""icons.py ALEPH: Aleph's icons as a font, one letter each, and their names in src/icons.rs.

ALEPH is a checkout of Aleph. The drawings are Microsoft's Fluent UI System
Icons (MIT), as its fluent-icons.ts has them. Needs fontTools.
"""
import re, sys
from pathlib import Path
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.cu2quPen import Cu2QuPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.svgLib.path import parse_path

WANTED = """add:16 apps:16f arrow_left:20 arrow_right:20 calendar_ltr:16f checkmark:16 chevron_down:12 chevron_down:16
chevron_right:12 chevron_right:16 chevron_up:16 chevron_up_down:16 dark_theme:20f delete:16f dismiss:16 folder_add:24 folder_open:16f
folder_open:24 info:16f keyboard:16f library:16f link:16f location:16f map:16f molecule:16f notebook:16f options:20 panel_left:16f panel_left_contract:20
panel_left_expand:20 search:16 settings:20 square_multiple:16 tag:16f text_field:16f""".split()
UNITS = 2048

aleph, here = Path(sys.argv[1]), Path(__file__).resolve().parent.parent / "crates/aleph-desktop"
text = (aleph / "packages/desktop/src/assets/icons/fluent-icons.ts").read_text()

def drawing(name, size, kind):
    """The paths of one icon: `name: { 16: { regular: ['M...'], filled: [...] } }`."""
    icon = re.search(rf"^\s*'?{name}'?: \{{(.*?)^  \}},", text, re.S | re.M).group(1)
    at = re.search(rf"'?{size}'?: \{{(.*?)\}}", icon, re.S).group(1)
    return re.findall(r"['\"]([^'\"]+)['\"]", re.search(rf"{kind}: \[(.*?)\]", at, re.S).group(1))

glyphs, cmap, names = {".notdef": TTGlyphPen(None).glyph()}, {}, []
for want in WANTED:
    name, size = want.split(":")
    for kind in ["regular", "filled"][: 2 if size.endswith("f") else 1]:
        px = int(size.rstrip("f"))
        pen, k = TTGlyphPen(None), UNITS / px
        to = TransformPen(Cu2QuPen(pen, 1.0, reverse_direction=True), (k, 0, 0, -k, 0, UNITS))
        for d in drawing(name, px, kind):
            # Some go on from a shape they closed with no move, which fontTools can't read.
            parse_path(re.sub(r"z(?=[^mz])", "zm0 0", d), to)
        code, id = 0xE000 + len(names), f"{name}_{px}{'_filled' if kind == 'filled' else ''}"
        glyphs[id], cmap[code] = pen.glyph(), id
        names.append((id.upper(), code))

f = FontBuilder(UNITS, isTTF=True)
f.setupGlyphOrder(list(glyphs))
f.setupCharacterMap(cmap)
f.setupGlyf(glyphs)
f.setupHorizontalMetrics({g: (UNITS, f.font["glyf"][g].xMin if g != ".notdef" else 0) for g in glyphs})
f.setupHorizontalHeader(ascent=UNITS, descent=0)
f.setupNameTable({"familyName": "Aleph Icons", "styleName": "Regular"})
f.setupOS2(sTypoAscender=UNITS, sTypoDescender=0, usWinAscent=UNITS, usWinDescent=0)
f.setupPost()
f.font["head"].created = f.font["head"].modified = 0
f.font.recalcTimestamp = False
f.save(here / "assets/fonts/Icons.ttf")
print(len(names), "icons")
rows = "\n".join(f"pub const {n}: char = '\\u{{{c:x}}}';" for n, c in names)
(here / "src/icons.rs").write_text(f'''//! Aleph's icons, each a letter of a font of their own (`tools/icons.py`, which
//! writes this file too). Their number is the size they were drawn for.

use eframe::egui::{{Align2, Color32, FontFamily, FontId, Painter, Pos2}};

pub fn font(size: f32) -> FontId {{
    FontId::new(size, FontFamily::Name("icons".into()))
}}

/// Draws one around its middle.
pub fn paint(p: &Painter, icon: char, middle: Pos2, size: f32, color: Color32) {{
    p.text(middle, Align2::CENTER_CENTER, icon, font(size), color);
}}

{rows}
''')
