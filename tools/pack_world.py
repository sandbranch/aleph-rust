"""Packs Natural Earth's outlines (public domain) into the Map's world.

    python3 -I pack_world.py GEOJSON_FOLDER OUT

Every point is two 16-bit numbers, degrees times 180: some 600 meters, which
is finer than the 1:50m outlines are drawn.
"""
import json, struct, sys

src, out = sys.argv[1:3]
load = lambda name: json.load(open(f"{src}/{name}.geojson", encoding="utf-8"))["features"]
buf = bytearray(b"WLD1")
num = lambda n: buf.extend(struct.pack("<I", n))
q = lambda v, most: max(-most, min(most, round(v * 180)))


def line(points):
    kept = []
    for lon, lat in ((p[0], p[1]) for p in points):
        p = (q(lon, 32400), q(max(-85, min(85, lat)), 32400))
        if not kept or kept[-1] != p:
            kept.append(p)
    return kept


def put(lines):
    num(len(lines))
    for l in lines:
        num(len(l))
        for p in l:
            buf.extend(struct.pack("<hh", *p))


def polygons(name):
    all_ = []
    for f in load(name):
        g = f["geometry"]
        for poly in g["coordinates"] if g["type"] == "MultiPolygon" else [g["coordinates"]]:
            rings = [r for r in (line(ring[:-1]) for ring in poly) if len(r) > 2]
            if rings:
                all_.append(rings)
    num(len(all_))
    for rings in all_:
        put(rings)
    return len(all_)


def text(s):
    b = s.encode()
    buf.append(len(b))
    buf.extend(b)


print("land", polygons("ne_50m_land"), "lakes", polygons("ne_50m_lakes"))
borders = []
for f in load("ne_50m_admin_0_boundary_lines_land"):
    g = f["geometry"]
    borders += [line(l) for l in (g["coordinates"] if g["type"] == "MultiLineString" else [g["coordinates"]])]
put([b for b in borders if len(b) > 1])
names = [(p["NAME"], p["LABEL_X"], p["LABEL_Y"], p["MIN_LABEL"], 0) for p in (f["properties"] for f in load("ne_50m_admin_0_countries"))]
cities = [(p["name"], p["longitude"], p["latitude"], p["min_zoom"], max(int(p["pop_max"]), 0)) for p in (f["properties"] for f in load("ne_10m_populated_places_simple"))]
for kind in (names, sorted(cities, key=lambda c: -c[4])):
    num(len(kind))
    for name, lon, lat, zoom, people in kind:
        text(name)
        buf.extend(struct.pack("<hhBI", q(lon, 32400), q(lat, 32400), round(zoom * 10), people))
open(out, "wb").write(buf)
print(len(borders), "borders", len(names), "countries", len(cities), "cities", len(buf), "bytes")
