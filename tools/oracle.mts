// What Aleph's own parser reads in the fixtures, one entry a heading, for
// `crates/aleph-core/tests/oracle.rs` to compare with. Run it from an Aleph
// checkout with its dependencies installed:
//
//   cd <aleph>/packages/desktop
//   node_modules/.bin/tsx <aleph-rust>/tools/oracle.mts <aleph>
import { readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { join, relative, resolve } from 'node:path'

const { parse, splitWrittenMark, scanHeadings } = await import(resolve(process.argv[2]!, 'packages/org/src/index.ts'))
const fixtures = resolve(import.meta.dirname, '../crates/aleph-core/tests/fixtures')

function* orgFiles(dir: string): Generator<string> {
  for (const name of readdirSync(dir).sort()) {
    const at = join(dir, name)
    if (statSync(at).isDirectory()) yield* orgFiles(at)
    else if (name.endsWith('.org')) yield at
  }
}

const out: Record<string, unknown[]> = {}
for (const file of orgFiles(fixtures)) {
  const { body } = splitWrittenMark(readFileSync(file, 'utf8'))
  const starts: number[] = [...scanHeadings(body).starts]
  // Each heading alone: `parse` folds a Properties outline into its node, and
  // the reader here keeps an outline's headings as they stand.
  out[relative(fixtures, file)] = starts.map((at, i) => {
    const b = parse(body.slice(at, starts[i + 1]), 'UTC')[0]
    if (b === undefined) return null
    return { level: b.level, content: b.content, task: b.task, tags: b.tags, id: b.id, kind: b.kind, note: b.note, query: b.queryJson, color: b.color, header: b.codeHeader, properties: b.properties }
  })
}
writeFileSync(join(fixtures, 'oracle.json'), `${JSON.stringify(out, null, 1)}\n`)
console.log(Object.entries(out).map(([f, b]) => `${f}: ${b.length}`).join('\n'))
