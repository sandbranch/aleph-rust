"""Makes a large invented workspace to measure with, the same each time.

    python3 tools/big_workspace.py FOLDER

9,000 Library pages in a year of files, 365 days, tags, a property a formula
sets, links and places: 58,397 headings.
"""
import datetime, pathlib, random, sys

r = random.Random(7)
out = pathlib.Path(sys.argv[1])
if out.exists() and any(out.iterdir()):
    sys.exit(f"{out} isn't empty")
for d in ("library", "calendar"):
    (out / d).mkdir(parents=True, exist_ok=True)
WORDS = "harbour ledger tide varnish oak larch rib plank keel sail mast rope lantern chart gull pier anchor buoy current swell north survey invoice meeting draft garden bread kettle window ladder copper brass canvas needle thread letter answer question reason winter spring".split()
n = 0


def new_id():
    global n
    n += 1
    return f"01a30000-0000-7000-b000-{n:012x}"


def says(k):
    return " ".join(r.choice(WORDS) for _ in range(k)).capitalize()


def node(stars, text, id_=None, *lines):
    return f"{'*' * stars} {text}\n:PROPERTIES:\n:ID: {id_ or new_id()}\n" + "".join(f"{l}\n" for l in lines) + ":END:\n"


def top(kind, title):
    return f":PROPERTIES:\n:ID: 00000000-0000-0000-0000-00000000000{kind}\n:END:\n#+title: {title}\n"


tags = [w for w in WORDS[:12]]
hours, rate, cost = new_id(), new_id(), new_id()
pages = [(new_id(), says(r.randint(2, 5))) for _ in range(9000)]
link = lambda: (lambda p: f"[[id:{p[0]}][{p[1]}]]")(r.choice(pages[:2500]))
text = lambda: says(r.randint(4, 14)) + (f" with {link()}" if r.random() < 0.4 else "")


def page(p):
    lines = [f":hours: {r.randint(1, 40)}", f":rate: {r.randint(5, 90)}"] if r.random() < 0.3 else []
    if r.random() < 0.03:
        lines += [f":GEO: {r.uniform(-50, 65):.5f},{r.uniform(-120, 150):.5f}", ":RADIUS: 10000"]
    body = node(1, f"{p[1]}  :{r.choice(tags)}:", p[0], *lines)
    for _ in range(r.randint(1, 5)):
        body += node(2, text())
        for _ in range(r.choice((0, 0, 0, 1, 2))):
            body += node(3, text())
    return body


for m in range(12):
    (out / f"library/2026-{m + 1:02}.org").write_text("".join(page(p) for p in pages[m::12]))
day, month = datetime.date(2026, 1, 1), {}
while day.year == 2026:
    s = month.setdefault(f"{day:%Y-%m}", [f":PROPERTIES:\n:ID: 00000000-0000-0000-0003-0000{day:%Y%m}00\n:END:\n#+title: {day:%Y-%m %B}\n"])
    s.append(node(1, f"{day:%Y-%m-%d %A}", f"00000000-0000-0000-0003-0000{day:%Y%m%d}"))
    s += [node(2, ("TODO " if r.random() < 0.2 else "") + text()) for _ in range(r.randint(5, 25))]
    day += datetime.timedelta(1)
for name, s in month.items():
    (out / f"calendar/{name}.org").write_text("".join(s))
(out / "home.org").write_text(top(8, "Home") + "".join(node(1, text()) for _ in range(60)))
(out / "tags.org").write_text(top(4, "Tags") + "".join(node(1, t) for t in tags))
number = (":TYPE: number", ":MULTI: false")
(out / "properties.org").write_text(
    top(5, "Properties") + node(1, "hours", hours, *number) + node(1, "rate", rate, *number) + node(1, "cost", cost, *number, ":SET_BY: formula")
    + node(2, f"=[@[[id:{hours}][hours]]]*[@[[id:{rate}][rate]]]", None, ":KIND: formula"))
