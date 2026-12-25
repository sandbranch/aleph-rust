// What Aleph's own reader and writer make of a heading's markup, on texts made
// here, for `crates/aleph-core/tests/inline.rs` to compare with. Run it as
// `oracle.mts`.
import { writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

const { readStyled, writeInline, emphasisClosedAt } = await import(resolve(process.argv[2]!, 'packages/shared/src/org-inline.ts'))
const { textToContent } = await import(resolve(process.argv[2]!, 'packages/shared/src/org-inline.ts'))
const fixtures = resolve(import.meta.dirname, '../crates/aleph-core/tests/fixtures')

// The same texts every time.
let seed = 7
const next = (n: number) => {
  seed = (Math.imul(seed, 1103515245) + 12345) & 0x7fffffff
  return (seed >> 8) % n
}
const pick = <T,>(of: readonly T[]): T => of[next(of.length)]!
const LINK = '[[id:a][Ana]]'
const BITS = ['a', 'b c', ' ', ' ', '*', '/', '_', '+', '=', '==', '~', '`', '.', '(', ')', '-', '\u200b', LINK, '\u2019', '[[', '*x*', '~y~', '==z==']
const STYLES = ['bold', 'italic', 'underline', 'strike', 'highlight']

const said = (pieces: any[]) => pieces.map(p => [p.kind === 'atom' ? '@' : p.text, p.kind === 'code' ? p.mark : '', p.em.join(' ')])
const read = []
for (let i = 0; i < 1500; i++) {
  const bits = Array.from({ length: 2 + next(9) }, () => pick(BITS))
  const segments: any[] = []
  for (const b of bits) {
    const last = segments[segments.length - 1]
    if (b === LINK) segments.push({ kind: 'atom', text: b })
    else if (last?.kind === 'text') last.text += b
    else segments.push({ kind: 'text', text: b })
  }
  read.push([bits.join(''), said(readStyled(segments))])
}

const write = []
for (let i = 0; i < 1500; i++) {
  const pieces: any[] = []
  for (let n = 1 + next(5); n > 0; n--) {
    const em = STYLES.filter(() => next(4) === 0)
    const last = pieces[pieces.length - 1]
    const kind = next(6)
    if (kind === 0) pieces.push({ kind: 'raw', text: LINK, em })
    // Two code pieces side by side are one here, as they are in the editor.
    else if (kind === 1 && last?.kind !== 'code') pieces.push({ kind: 'code', text: Array.from({ length: 1 + next(4) }, () => pick(BITS.filter(b => b !== LINK && b !== '\u200b'))).join(''), mark: pick(['~', '~', '=']), em })
    else pieces.push({ kind: 'text', text: Array.from({ length: 1 + next(4) }, () => pick(BITS.filter(b => b !== LINK && b !== '\u200b'))).join(''), em })
  }
  write.push([pieces.map(p => [p.kind === 'raw' ? '@' : p.text, p.kind === 'code' ? p.mark : '', p.em.join(' ')]), writeInline(pieces)])
}

const typed = []
for (let i = 0; i < 300; i++) {
  const text = Array.from({ length: 2 + next(7) }, () => pick(BITS.filter(b => b !== LINK && b !== '\u200b'))).join('')
  const hit = emphasisClosedAt(text, text.length)
  typed.push([text, hit === null ? null : [hit.start, hit.em], textToContent(text, { separator: ';', decimal: '.' })])
}
writeFileSync(join(fixtures, 'inline.json'), `{"read":[\n${read.map(r => JSON.stringify(r)).join(',\n')}],\n"write":[\n${write.map(r => JSON.stringify(r)).join(',\n')}],\n"typed":[\n${typed.map(r => JSON.stringify(r)).join(',\n')}]}\n`)
