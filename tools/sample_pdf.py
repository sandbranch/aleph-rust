#!/usr/bin/env python3
"""Writes the sample's PDF, plain enough to read as text: sample/assets/steaming.pdf.

Three pages of invented text in the fonts every reader has, with a word broken
over a line, a table of contents that leads to its pages, and a web link.
"""
import pathlib
import sys

W, H = 420, 595
PAGES = [
    ("Steaming planks", [
        "A short guide for a small yard", "",
        "@1 The box", "@2 The bend", "",
        "Larch, oak and elm all bend when they are hot and wet",
        "all the way through. The box has to hold steam for an",
        "hour to the inch, and the plank has to be on the boat",
        "within half a minute of leaving it.", "",
        "Work with a second pair of hands and rehearse the walk from",
        "the box to the boat with a cold plank first.",
    ]),
    ("The box", [
        "Four meters of drain pipe, a kettle, and rags at both",
        "ends make a good box. Slope it, so that the water runs",
        "back, and lay the plank on dowels, so that steam reaches",
        "its underside as well.", "",
        "Measure the heat at the far end. Under ninety-five de-",
        "grees the lignin stays stiff, and the plank will split on",
        "the outside of the turn.",
    ]),
    ("The bend", [
        "Start at the stem and walk aft, one clamp to a frame.",
        "Never go back to tighten a clamp until the plank is home",
        "along its whole length.", "",
        "Leave it overnight. It springs back a little, about one",
        "part in twenty, so bend it that much past the mold.", "",
        "> More on wood and water: example.org/larch",
    ]),
]


def text(s):
    return s.replace("\\", r"\\").replace("(", r"\(").replace(")", r"\)")


def main(out):
    objs = {1: "<< /Type /Catalog /Pages 2 0 R /Names << /Dests << /Names [(box) [4 0 R /XYZ 0 540 0] (bend) [5 0 R /XYZ 0 540 0]] >> >> >>"}
    n = len(PAGES)
    objs[2] = f"<< /Type /Pages /Count {n} /Kids [{' '.join(f'{3 + i} 0 R' for i in range(n))}] /MediaBox [0 0 {W} {H}] >>"
    fonts = "/Font << /T << /Type /Font /Subtype /Type1 /BaseFont /Times-Bold >> /B << /Type /Font /Subtype /Type1 /BaseFont /Times-Roman >> >>"
    for i, (title, lines) in enumerate(PAGES):
        ops, links, y = [f"BT /T 22 Tf 48 520 Td ({text(title)}) Tj ET"], [], 486
        for line in lines:
            if line.startswith("@"):
                name = ["box", "bend"][int(line[1]) - 1]
                links.append(f"<< /Type /Annot /Subtype /Link /Border [0 0 0] /Rect [48 {y - 4} 160 {y + 11}] /A << /S /GoTo /D ({name}) >> >>")
                line = f"{line[3:]}, page {int(line[1]) + 1}"
            elif line.startswith("> "):
                line = line[2:]
                links.append(f"<< /Type /Annot /Subtype /Link /Border [0 0 0] /Rect [48 {y - 4} 300 {y + 11}] /A << /S /URI /URI (https://example.org/larch) >> >>")
            if line:
                ops.append(f"BT /B 13 Tf 48 {y} Td ({text(line)}) Tj ET")
            y -= 19
        ops.append(f"0.6 0.45 0.3 RG 3 w 48 {y - 20} m {W / 2} {y - 20 - 25 * i} {W / 2} {y - 20 - 25 * i} {W - 48} {y - 20} c S")
        body = "\n".join(ops)
        objs[3 + i] = f"<< /Type /Page /Parent 2 0 R /Contents {3 + n + i} 0 R /Resources << {fonts} >> /Annots [{' '.join(links)}] >>"
        objs[3 + n + i] = f"<< /Length {len(body)} >>\nstream\n{body}\nendstream"
    pdf, at = "%PDF-1.4\n", {}
    for k in sorted(objs):
        at[k] = len(pdf)
        pdf += f"{k} 0 obj\n{objs[k]}\nendobj\n"
    start = len(pdf)
    pdf += f"xref\n0 {len(objs) + 1}\n0000000000 65535 f \n" + "".join(f"{at[k]:010} 00000 n \n" for k in sorted(objs))
    pdf += f"trailer << /Size {len(objs) + 1} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n"
    out.parent.mkdir(exist_ok=True)
    out.write_bytes(pdf.encode("latin-1"))


root = pathlib.Path(__file__).resolve().parent.parent
main(pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else root / "sample/assets/steaming.pdf")
