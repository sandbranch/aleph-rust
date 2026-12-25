// What Aleph's own evaluator answers on its corpus of formulas and some more,
// and on the formulas of the test corpus's files, for
// `crates/aleph-core/tests/formulas.rs` to compare with. Run it as `oracle.mts`.
import { readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

const shared = (p: string) => import(resolve(process.argv[2]!, 'packages/shared/src/formula', p))
const main = (p: string) => import(resolve(process.argv[2]!, 'packages/desktop/electron/main', p))
const { evaluateText } = await shared('evaluate.ts')
const { testWorld, DOT } = await shared('test-world.ts')
const { date, fail } = await shared('values.ts')
const { ORACLE_CORPUS, ORACLE_LISTS, ORACLE_TODAY, ORACLE_VALUES } = await shared('oracle/corpus.ts')
const { joinFolder } = await import(resolve(process.argv[2]!, 'packages/org/src/index.ts'))
const { openMemoryDatabase } = await main('db/index.ts')
const { loadWorkspace } = await main('org-sync/load.ts')
const { executeSearchQuery, getSearchQuery } = await main('services/search.ts')
const { FormulaKeeper } = await main('services/formula-kept.ts')
const { bodiesOf } = await main('services/formula-inline.ts')
const { inlineCellKey } = await shared('cell-key.ts')

type Cell = number | string | boolean | null | { date?: string; error?: string }
const node = (c: Cell) => {
  if (c === null) return {}
  if (typeof c === 'number' || typeof c === 'string') return { value: c }
  if (typeof c === 'boolean') return { value: { kind: 'boolean', value: c } }
  return { value: c.date !== undefined ? date(c.date) : c.error === '#DIV/0!' ? fail('#DIV/0!', 'division-by-zero') : fail('#VALUE!', 'not-a-number') }
}
const nodes: Record<string, unknown> = {}
for (const [name, items] of Object.entries(ORACLE_LISTS as Record<string, Cell[]>)) {
  nodes[name] = { value: name, rows: items.map((_, i) => `${name}.${i}`) }
  items.forEach((c, i) => (nodes[`${name}.${i}`] = node(c)))
}
for (const [name, c] of Object.entries(ORACLE_VALUES as Record<string, Cell>)) nodes[name] = node(c)
const world = testWorld({ self: 'formula', nodes, today: ORACLE_TODAY })

const show = (v: any): unknown => {
  switch (v.kind) {
    case 'list':
      return v.head.map(show)
    case 'number':
      return v.value
    case 'text':
      return `"${v.value}`
    case 'boolean':
      return v.value
    case 'date':
      return v.minutes === undefined ? v.day : `${v.day}+${v.minutes}`
    case 'error':
      return v.code
    default:
      return null
  }
}
const more = [
  '=LET(x;2;y;x+1;x*y)', '=LET(l;FILTER(@L8;@L8>10);SUM(l)/COUNT(l))', '=LET(x;1;LET(x;2;x)+x)', '=LET(x;1)', '=LET(SUM;1;2)', '=LET(a.b;1;2)',
  '=@L8*2', '=@L8+@L3', '=-@L8', '=@L8%', '=FILTER(@L3;@L4>30)', '=SORT(@L3)', '=SORT(@L8;1;-1)', '=SORTBY(@L12;@L13;-1)', '=UNIQUE(TEXTSPLIT("a,b,A,c";","))',
  '=UNIQUE(TEXTSPLIT("a,b,A,c";",");FALSE;TRUE)', '=REGEXALL("a1b22c333";"\\d+")', '=TEXTSPLIT("a--b-c";"-";TRUE)', '=IF(@L8>10;"big";"small")', '=ROUND(@L8/3;1)',
  '=SUM(FILTER(@L4;@L3="ab"))', '=nothing', '=SUM(', '="a" b', '=(1', '=1+', '=UNKNOWN(1)', '=ABOVE', '=CHILDREN', '=PARENT', '=ANCESTOR(0)', '=THIS+1', '=[[https://example.org][x]]+1',
  '=[[id:gone][gone]]', '=TRUE+1', '="é"="E"', '="É"="é"', '="a"<"B"', '="_a"<"a"', '="2"<"10"', '=1234567.891', '=1E21', '=0.0000001', '=1/3', '="x"&1/3', '=TODAY()+1', '=TODAY()&""',
  '=LEN("🛶")', '=LEFT("🛶a";2)', '=FIND("a";"🛶a")', '=TEXT(1234.5;"#,##0.00")', '=TEXT(-3;"0;(0)")', '=TEXT(0.256;"0.0%")', '=TEXT(TODAY();"dddd d mmmm yyyy")', '=TEXT(1;"q")',
]
const seen = new Set<string>()
const texts: string[] = [...ORACLE_CORPUS.map((e: { formula: string }) => e.formula), ...more].filter((f) => !seen.has(f) && seen.add(f))
const formulas = texts.map((formula) => {
  const got = evaluateText(formula.replace(/@([LV]\d+)/gu, (_, n: string) => `[[id:${n}][${n}]]`), world, DOT)
  return [formula, got === null ? '#ERROR!' : show(got.value)]
})

const corpus = resolve(import.meta.dirname, '../crates/aleph-core/tests/fixtures/corpus')
const files = new Map<string, string>()
for (const sub of ['', 'calendar', 'library'])
  for (const name of readdirSync(join(corpus, sub)).sort()) if (name.endsWith('.org')) files.set(join(sub, name), readFileSync(join(corpus, sub, name), 'utf8'))
const db = openMemoryDatabase()
loadWorkspace(db, joinFolder(files).text)
const ctx: any = { db, requestOrgSync: () => {} }
const keeper = new FormulaKeeper({
  searchRows: async (c: any, id: string) => {
    const query = getSearchQuery(c, id)
    return query === null ? null : (await executeSearchQuery(ctx, id, query)).map((r: any) => r.block.id)
  },
})
ctx.formulas = keeper
keeper.open(ctx)
await keeper.settled()
const rows = db.prepare(`SELECT id, content, kind FROM blocks WHERE kind = 'formula' OR content LIKE '%{=%' ORDER BY id`).all() as Array<{ id: string; content: string; kind: string | null }>
const values = []
for (const { id, content, kind } of rows) {
  const keys: Array<[string | null, string]> = kind === 'formula' ? [[null, id]] : bodiesOf(content).map((b: string) => [b, inlineCellKey(id, b)])
  for (const [body, key] of keys) {
    let kept = keeper.valuesOf(ctx, [key])[key]
    for (let i = 0; i < 20 && (kept === undefined || 'pending' in kept); i++) {
      await new Promise((r) => setTimeout(r, 10))
      kept = keeper.valuesOf(ctx, [key])[key]
    }
    values.push([id, body, kept !== undefined && 'value' in kept ? show(kept.value) : 'pending'])
  }
}
writeFileSync(
  resolve(corpus, '../formulas.json'),
  JSON.stringify({ today: ORACLE_TODAY, lists: ORACLE_LISTS, values: ORACLE_VALUES, formulas, rows: values }).replaceAll('],["', '],\n["'),
)
console.log(`${formulas.length} formulas, ${values.length} in the files`)
process.exit(0)
