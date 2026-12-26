// The ways Aleph's own "Connect X to Y" finds between nodes of the corpus, for
// `crates/aleph-core/tests/trails.rs` to compare with. Run it as `oracle.mts`.
import { readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

const main = (p: string) => import(resolve(process.argv[2]!, 'packages/desktop/electron/main', p))
const { joinFolder } = await import(resolve(process.argv[2]!, 'packages/org/src/index.ts'))
const { openMemoryDatabase } = await main('db/index.ts')
const { loadWorkspace } = await main('org-sync/load.ts')
const { readTrailGraph, heldBy } = await main('services/trail-graph.ts')
const { findPaths, reachable, nearest } = await main('services/trail-search.ts')
const { addMeaningHops } = await main('services/trail-meaning.ts')
const { pathRows, stopLabels } = await main('services/trail-rows.ts')

const fixtures = resolve(import.meta.dirname, '../crates/aleph-core/tests/fixtures')
const files = new Map<string, string>()
for (const sub of ['', 'calendar', 'library']) {
  for (const name of readdirSync(join(fixtures, 'trails', sub)).sort()) {
    if (name.endsWith('.org')) files.set(join(sub, name), readFileSync(join(fixtures, 'trails', sub, name), 'utf8'))
  }
}
const db = openMemoryDatabase()
loadWorkspace(db, joinFolder(files).text)

/** A made-up nearness of two nodes, the same on both sides: enough to try the rules of meaning hops. */
function near(a: string, b: string): number {
  let h = 0x811c9dc5
  for (const c of a < b ? a + b : b + a) h = Math.imul(h ^ c.charCodeAt(0), 0x01000193) >>> 0
  return (h % 1000) / 1000
}
const semantic = {
  status: async () => ({ indexing: false, indexed: 1, total: 1 }),
  similarity: async (l: Array<{ blockId: string }>, r: Array<{ blockId: string }>) => Float32Array.from(l.flatMap((a) => r.map((b) => near(a.blockId, b.blockId)))),
}
const ctx = { db, semantic, requestOrgSync: () => {} }

const plain = readTrailGraph(ctx)
const ids = ([...plain.edges.keys()] as string[]).sort()
const edges = Object.fromEntries(ids.map((id) => [id, plain.edges.get(id).map((e: { to: string; kind: string; reason: string }) => `${e.to} ${e.kind} ${e.reason}`)]))
const tags = (id: string) => (db.prepare('SELECT tag FROM block_tags WHERE block_id = ? ORDER BY tag').pluck().all(id) as string[]).join(' ')
type Path = { stops: string[]; hops: Array<{ kind: string; reason: string; score?: number }>; cost: number; alike?: Path[] }
const tell = (p: Path): unknown => ({ stops: p.stops, rows: pathRows(p, stopLabels(db, p.stops)), cost: p.cost, ...(p.alike ? { alike: p.alike.map(tell) } : {}) })

const open = ids.filter((id) => !plain.closed.has(id))
let seed = 7
const pick = () => open[(seed = (Math.imul(seed, 1103515245) + 12345) >>> 0) % open.length]!
const asked = []
for (let i = 0; i < 160; i++) {
  const [from, to] = [pick(), pick()]
  if (from === to) continue
  const found = findPaths(plain, from, to, { tagsOf: tags }) as Path[]
  const without = found.length > 1 ? (findPaths(plain, from, to, { tagsOf: tags, dismissed: new Set([found[0]!.stops.join(' ')]) }) as Path[]) : []
  const graph = readTrailGraph(ctx)
  if (i % 2 === 0) await addMeaningHops(ctx, graph, from, to, { side: 40, threshold: 0.97, perBlock: 3, scale: 10 })
  asked.push({ from, to, paths: found.map(tell), without: without.map(tell), ...(i % 2 === 0 ? { near: (findPaths(graph, from, to, { tagsOf: tags }) as Path[]).map(tell) } : {}) })
}
const reach = open.map((id) => [id, [...reachable(plain, id)].filter((t) => !plain.closed.has(t) && !heldBy(plain, id).has(t)).length, nearest(plain, id, 10)])
writeFileSync(join(fixtures, 'trails.json'), `${JSON.stringify({ edges, crowded: [...plain.crowded].sort(), asked, reach })}\n`)
console.log(`${ids.length} nodes joined, ${asked.length} questions, ${asked.filter((a) => a.paths.length > 0).length} with an answer, ${asked.filter((a) => a.paths.some((p) => 'alike' in (p as object))).length} that fold, ${asked.filter((a) => a.near && JSON.stringify(a.near) !== JSON.stringify(a.paths)).length} changed by meaning, ${plain.crowded.size} crowded`)
