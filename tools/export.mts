// What Aleph writes for each node of the corpus as Markdown, for
// `crates/aleph-core/tests/export.rs` to compare with. Run it as `oracle.mts`.
import { readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

const main = (p: string) => import(resolve(process.argv[2]!, 'packages/desktop/electron/main', p))
const { joinFolder } = await import(resolve(process.argv[2]!, 'packages/org/src/index.ts'))
const { toMarkdown } = await import(resolve(process.argv[2]!, 'packages/export/src/index.ts'))
const { openMemoryDatabase } = await main('db/index.ts')
const { loadWorkspace } = await main('org-sync/load.ts')
const { exportNode } = await main('services/document-export.ts')

const fixtures = resolve(import.meta.dirname, '../crates/aleph-core/tests/fixtures')
const nodes: Record<string, Record<string, string>> = {}
for (const corpus of ['corpus', 'trails']) {
  const files = new Map<string, string>()
  for (const sub of ['', 'calendar', 'library']) {
    for (const name of readdirSync(join(fixtures, corpus, sub)).sort()) {
      if (name.endsWith('.org')) files.set(join(sub, name), readFileSync(join(fixtures, corpus, sub, name), 'utf8'))
    }
  }
  const db = openMemoryDatabase()
  loadWorkspace(db, joinFolder(files).text)
  const ctx = { db, requestOrgSync: () => {} }
  const out: Record<string, string> = {}
  const ids = db.prepare("SELECT id FROM blocks WHERE id NOT IN (SELECT block_id FROM trash) AND id NOT LIKE '00000000-0000-0000-0000-%' ORDER BY id").pluck().all() as string[]
  for (const id of ids) out[id] = (await exportNode(ctx, id, 'markdown')).bytes as string
  nodes[corpus] = out
}

// The marks, the escapes and the starts of a line that Markdown would take for its own.
const kinds = ['heading', 'paragraph', 'quote', 'code', 'figure'] as const
const texts = ['plain', ' spaced ', 'a*b_c`d', '# not a heading', '- not a list', '12. not a list', '3) nor this', '> no quote', '[x](y) <b> ~ |', '``two`` ticks', '`', '', '   ', 'one\ntwo']
const marks = [[], ['bold'], ['bold', 'italic'], ['underline', 'highlight'], ['strike']]
const cases = []
for (const type of kinds) {
  for (const text of texts) {
    for (const m of marks) {
      for (const more of [{}, { code: true }, { href: 'https://a.example/x (y) z' }]) {
        if ((type === 'code' || type === 'figure') && (m.length > 0 || Object.keys(more).length > 0)) continue
        const runs = [{ text, marks: m, ...more }]
        const block = type === 'code' ? { type, text, language: 'rust' } : type === 'figure' ? { type, label: text, path: 'assets/a (1).png' } : type === 'heading' ? { type, level: 3, runs, task: 'done' } : { type, runs }
        cases.push({ block, markdown: toMarkdown({ title: 'T', blocks: [block] }) })
      }
    }
  }
}
writeFileSync(join(fixtures, 'export.json'), `${JSON.stringify({ nodes, cases })}\n`)
console.log(`${Object.values(nodes).map((n) => Object.keys(n).length).join(' and ')} nodes, ${cases.length} cases`)
