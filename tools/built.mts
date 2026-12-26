// What Aleph builds from a tag's formula, for crates/aleph-core/tests/built.rs
// to compare with. Run it as `oracle.mts`:
//
//   cd ALEPH/packages/desktop && node_modules/.bin/tsx THIS/tools/built.mts ALEPH > THIS/crates/aleph-core/tests/fixtures/built.json
import { resolve } from 'node:path'

const main = (p: string) => import(resolve(process.argv[2]!, 'packages/desktop/electron/main', p))
const { openMemoryDatabase } = await main('db/index.ts')
const { loadWorkspace } = await main('org-sync/load.ts')
const { serializeWorkspace } = await main('org-sync/sync.ts')
const { TextBuilds } = await main('services/built-text.ts')
const { settleBuilds, stepBuilds } = await main('services/built-settle.ts')

const drawer = (of: string, extra = '') => `:PROPERTIES:\n:ID: ${of}\n:CREATED: [2026-10-16 Fri 09:00]\n${extra}:END:\n`
const own = (id: string) => `[@[[id:${id}][${id}]]]`
const people = own('people')
const formulas = [
  `=TEXTJOIN(" / "; TRUE; THIS; TEXTJOIN(" · "; TRUE; TEXTJOIN(", "; TRUE; ${people}); TEXT(${own('when')}; "d mmm")))`,
  '=THIS', '=THIS & " / " & THIS', '="Meet: " & THIS', '=UPPER(THIS)', '=IF(LEN(THIS) > 5; THIS; "short")', `=TEXT(${own('when')}; "d mmm")`, '=1/0', '=(', '=THIS & PARENT',
  '=THIS & TODAY()', `=THIS & ${own('total')}`, `=TEXT(${own('made')}; "d mmm")`, `=LET(x;THIS;x&" "&TEXTJOIN(", ";TRUE;x[[[id:people][people]]]))`, `=TEXTJOIN(", "; TRUE; ${people})`, '=LEN(THIS)', '="*a* [[id:ada][Ada]] /b/"',
  '=THIS & [[id:ada][Ada]]', `=${own('count')} & " × " & THIS`, '=""', '=THIS&CHAR(10)&"two"', `=THIS & " " & ${own('gone')}`, '=COUNT(CHILDREN)',
]
const rows = (formula: string) => `* Root
${drawer('00000000-0000-0000-0000-000000000001')}** Home
${drawer('00000000-0000-0000-0000-000000000008')}*** Ada Brook
${drawer('ada')}*** Ben *Ortiz*
${drawer('ben')}*** Kickoff  :meeting:
${drawer('kickoff', ':people: [[id:ada][Ada Brook]] [[id:ben][Ben Ortiz]]\n:when: <2026-10-16 Fri>\n:count: 3\n')}*** Meet [[id:ada][Ada]] *now*  :meeting:
${drawer('marks')}*** 2026  :meeting:
${drawer('number', ':when: <2026-01-02 Fri 14:00>\n')}***   :meeting:
${drawer('empty', ':people: [[id:ada][Ada Brook]]\n')}*** One  :meeting:
${drawer('one', ':people: [[id:two][Two]]\n')}*** Two  :meeting:
${drawer('two', ':people: [[id:one][One]]\n')}*** Leads  :meeting:
${drawer('leads', ':people: [[id:kickoff][Kickoff]]\n')}*** By hand  :meeting:
${drawer('hand', ':TEXT: Hand\n:BUILT: 00000000\n')}*** Stopped  :meeting:
${drawer('stopped', ':TEXT_BY: typed\n:TEXT: Stop\n')}*** Both  :meeting:alpha:
${drawer('both')}*** Named  :alpha:meeting:
${drawer('named', ':TEXT_BY: #meeting\n')}*** Plain  :below:
${drawer('below')}** Tags
${drawer('00000000-0000-0000-0000-000000000004')}*** meeting
${drawer('meeting', ':TEXT_BY: formula\n')}**** ${formula}
${drawer('made-formula', ':KIND: formula\n')}*** alpha
${drawer('alpha', ':TEXT_BY: formula\n')}**** ="A " & THIS
${drawer('alpha-formula', ':KIND: formula\n')}*** below
${drawer('below-tag', ':EXTENDS: meeting\n')}** Properties
${drawer('00000000-0000-0000-0000-000000000005')}*** people
${drawer('people', ':TYPE: free\n:MULTI: true\n:VALUES: nodes\n')}*** when
${drawer('when', ':TYPE: date\n:MULTI: false\n')}*** count
${drawer('count', ':TYPE: number\n:MULTI: false\n')}*** total
${drawer('total', ':TYPE: number\n:MULTI: false\n:SET_BY: formula\n')}*** made
${drawer('made', ':TYPE: date\n:MULTI: false\n:SET_BY: created\n')}`
const ids = ['ada', 'kickoff', 'marks', 'number', 'empty', 'one', 'two', 'leads', 'hand', 'stopped', 'both', 'named', 'below']
const out = formulas.map((formula) => {
  const db = openMemoryDatabase()
  const text = rows(formula)
  loadWorkspace(db, text)
  const builds = new TextBuilds(db)
  const built = Object.fromEntries(ids.map((id) => {
    const b = builds.of(id)
    return [id, b === null ? null : 'error' in b ? { error: b.error } : { content: b.content, place: b.place, before: b.before, after: b.after }]
  }))
  settleBuilds(db)
  for (let i = 0; i < 50; i++) stepBuilds(db)
  // The Notebook's part as the file holds it, once settled.
  const home = (serializeWorkspace(db) as string).split('\n** Tags\n')[0]!
  const kept = Object.fromEntries(ids.map((id) => {
    const at = home.indexOf(`:ID: ${id}\n`)
    const from = home.lastIndexOf('\n***', at) + 1
    return [id, home.slice(from, home.indexOf(':END:', at)).split('\n').filter((l) => !/^:(ID|CREATED|UPDATED|PROPERTIES):/.test(l) && l !== '')]
  }))
  return { formula, text, built, kept }
})
console.log(JSON.stringify(out, null, 1))
