// What Aleph reads of a page as its article, for `crates/aleph-desktop/tests/keep.rs`
// to compare with: its own script, on Readability, in jsdom. Run it as `oracle.mts`.
import { readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { createRequire } from 'node:module'
import { join, resolve } from 'node:path'

const desktop = resolve(process.argv[2]!, 'packages/desktop')
const require = createRequire(join(desktop, 'package.json'))
const { JSDOM } = require('jsdom')
const readability = readFileSync(require.resolve('@mozilla/readability/Readability.js'), 'utf8')
const source = readFileSync(join(desktop, 'electron/main/keep-page.ts'), 'utf8')
const written = /const EXTRACT = `([\s\S]*?)`\n/.exec(source)![1]!
const extract = written.replace(/\\\\/g, '\\')

const pages = resolve(import.meta.dirname, '../crates/aleph-desktop/tests/fixtures/pages')
const out: Record<string, unknown> = {}
for (const name of readdirSync(pages).filter((n) => n.endsWith('.html')).sort()) {
  const dom = new JSDOM(readFileSync(join(pages, name), 'utf8'), { url: `https://a.example/${name}`, runScripts: 'outside-only' })
  out[name] = dom.window.eval(`${readability}\n${extract}`)
}
writeFileSync(join(pages, 'articles.json'), `${JSON.stringify(out, null, 1)}\n`)
console.log(`${Object.keys(out).length} pages`)
