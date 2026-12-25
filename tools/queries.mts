// What Aleph's own search and views answer on the corpus, for
// `crates/aleph-core/tests/queries.rs` to compare with. Run it as `oracle.mts`.
import { readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

const main = (p: string) => import(resolve(process.argv[2]!, 'packages/desktop/electron/main', p))
const { joinFolder } = await import(resolve(process.argv[2]!, 'packages/org/src/index.ts'))
const { openMemoryDatabase } = await main('db/index.ts')
const { loadWorkspace } = await main('org-sync/load.ts')
const { executeSearchQuery } = await main('services/search.ts')
const { setBlockView } = await main('services/views.ts')
const { documentText, semanticDocuments } = await main('services/semantic-documents.ts')
const { getChildren } = await main('services/child-rows.ts')

const fixtures = resolve(import.meta.dirname, '../crates/aleph-core/tests/fixtures')
const files = new Map<string, string>()
for (const sub of ['', 'calendar', 'library']) {
  for (const name of readdirSync(join(fixtures, 'corpus', sub)).sort()) {
    if (name.endsWith('.org')) files.set(join(sub, name), readFileSync(join(fixtures, 'corpus', sub, name), 'utf8'))
  }
}
const db = openMemoryDatabase()
loadWorkspace(db, joinFolder(files).text)
const ctx = { db, requestOrgSync: () => {} }
const HOME = '00000000-0000-0000-0000-000000000008'

const ANA = 'fd000000-0000-4000-a000-000000000004'
const TODO = 'fc000000-0000-4000-a000-000000000001'
const text = (t: string, exact = false) => ({ kind: 'text', text: t, exact })
const tag = (op: string, ...tags: string[]) => ({ kind: 'tag', op, tags })
const rel = (relation: string, target: string, more = {}) => ({ kind: 'relation', relation, target, ...more })
const prop = (key: string, op: string, ...values: unknown[]) => ({ kind: 'property', key, op, values })
const num = (raw: string) => ({ type: 'number', raw })
const date = (raw: string) => ({ type: 'date', raw })
const free = (raw: string) => ({ type: 'free', raw })
const ref = (refBlockId: string) => ({ type: 'free', raw: '', refBlockId })
const all = (...children: unknown[]) => ({ kind: 'all', children })
const any = (...children: unknown[]) => ({ kind: 'any', children })
const not = (child: unknown) => ({ kind: 'not', child })
const filters: unknown[] = [
  text('ana'), text('Ána'), text('row'), text('rows'), text('a row', true), text('screening note'), text('zzz'), text(''),
  tag('has-any', 'task'), tag('has-any', 'fresh_tag'), tag('has-all', 'event', 'fresh_tag'), tag('exists'), tag('not-exists'), tag('has-any'),
  { kind: 'task', state: 'any' }, { kind: 'task', state: 'todo' }, { kind: 'task', state: 'done' },
  { kind: 'shape', shape: 'children' }, { kind: 'shape', shape: 'multi-placed' },
  ...['search', 'code', 'quote', 'trail', 'link', 'number', 'date', 'formula'].map((is) => ({ kind: 'block-kind', is })),
  { kind: 'origin', from: 'elsewhere' }, { kind: 'origin', from: 'pasted' }, { kind: 'origin', from: 'elsewhere', edited: 'no' },
  ...['child-of', 'parent-of', 'descendant-of', 'ancestor-of', 'links-to', 'linked-from', 'references', 'part-of', 'made-at'].flatMap((r) => [rel(r, ANA), rel(r, HOME)]),
  rel('part-of', TODO), rel('references', TODO), rel('part-of', ANA, { depth: 1 }),
  prop('rating', 'exists'), prop('rating', 'not-exists'), prop('rating', 'eq', num('5')), prop('rating', 'gte', num('4')), prop('rating', 'lt', num('5')), prop('rating', 'neq', num('5')),
  prop('status', 'has-any', ref(TODO)), prop('status', 'eq', ref(TODO)), prop('status', 'neq', ref(TODO)), prop('crew', 'has-any', ref(ANA)), prop('crew', 'has-all', ref(ANA), free('Lena Varga')),
  prop('hora', 'eq', date('2026-09-24')), prop('hora', 'gt', date('2026-10-01')), prop('hora', 'lt', date('2026-10-01')), prop('hora', 'exists'),
  prop('Venue', 'eq', free('Cinema Nova')), prop('Venue', 'exists'), prop('Energy level', 'exists'), prop('Energy level', 'eq', free('high')), prop('no such field', 'exists'),
  ...['before', 'after', 'on'].flatMap((op) => ['created', 'edited', 'done'].map((field) => ({ kind: 'time', field, op, date: '2026-10-28' }))),
  { kind: 'time', field: 'created', op: 'after', date: '2026-10-28T10:00' },
  all(tag('exists'), not(tag('has-any', 'task'))), any(text('ana'), tag('has-any', 'event')), not(any(tag('exists'), text('row'))), all(), any(),
]
const searches = []
for (const filter of filters) {
  const found = await executeSearchQuery(ctx, '', { filter, limit: 1000 })
  searches.push({ filter, ids: found.map((r: { block: { id: string } }) => r.block.id).sort() })
}

// Before any view is set: what the model reads of each node.
const documents = [...semanticDocuments(ctx, db.prepare('SELECT id FROM blocks').pluck().all() as string[])]
  .filter((d: { excludedBy: string[] }) => d.excludedBy.length === 0)
  .map((d: { blockId: string }) => [d.blockId, documentText(d, 'full')])
  .sort()

const defs = db.prepare('SELECT d.id, b.content FROM property_definitions d JOIN blocks b ON b.id = d.id').all() as Array<{ id: string; content: string }>
const def = (name: string) => defs.find((d) => d.content === name)!.id
const NONE = { sort: null, groupPropertyId: null, hideDone: false, showFields: null, showPath: false, where: null }
const by = (b: string, desc: boolean, propertyId: string | null = null) => ({ by: b, desc, propertyId })
const list = [
  NONE, { ...NONE, hideDone: true }, { ...NONE, sort: by('text', false) }, { ...NONE, sort: by('text', true) }, { ...NONE, sort: by('field', false, def('status')) },
  { ...NONE, groupPropertyId: def('status') }, { ...NONE, groupPropertyId: def('status'), sort: by('text', true), hideDone: true },
]
const views = list.map((view) => {
  setBlockView(ctx, HOME, view)
  const rows = [...getChildren(ctx, HOME)] as Array<{ block: { id: string }; placement: { position: string }; view?: { rank: number; group: { label: string } | null } }>
  if (rows[0]?.view !== undefined) rows.sort((a, b) => a.view!.rank - b.view!.rank)
  return { sort: view.sort, group: view.groupPropertyId, hideDone: view.hideDone, rows: rows.map((r) => [r.block.id, r.view?.group?.label ?? null]) }
})
writeFileSync(join(fixtures, 'queries.json'), `${JSON.stringify({ searches, views, documents }, null, 1)}\n`)
console.log(`${searches.length} searches, ${searches.filter((s) => s.ids.length > 0).length} that find something; ${views.length} views; ${documents.length} documents`)
