// Aleph's own History and this one, taking turns on one folder: each must
// find the other's versions, and lose none.
//   cd aleph/packages/desktop && node_modules/.bin/tsx <this file> <aleph> <the built example `versions`>
import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const [aleph, ours] = process.argv.slice(2)
const { WorkspaceHistory, historyBundleDir } = await import(join(aleph, 'packages/desktop/electron/main/history/workspace-history.ts'))
const root = mkdtempSync(join(tmpdir(), 'history-'))
const ws = join(root, 'ws')
mkdirSync(ws)
const page = (n: number) => `#+title: Home\n* Trip\n:PROPERTIES:\n:ID: trip\n:END:\n** Oars ${n}\n:PROPERTIES:\n:ID: oars\n:END:\n`
const start = Math.floor(Date.now() / 1000) - 1000
const expected: number[] = []
let wrong = 0
const git = (args: string[], repo: string) => execFileSync('git', args, { env: { ...process.env, GIT_DIR: repo } }).toString()
const theirs = async (at: number, during?: () => void) => {
  const dir = join(root, 'aleph')
  mkdirSync(dir, { recursive: true })
  const h = WorkspaceHistory.open({ gitPath: 'git', dir, build: 'b', bundles: historyBundleDir(ws), now: () => at * 1000 })
  h.recordAll(new Map([['home.org', readFileSync(join(ws, 'home.org'), 'utf8')]]), 'aleph')
  await h.settled()
  during?.()
  h.close()
  return git(['log', '--all', '--date-order', '--format=%ct'], join(dir, 'history.git')).trim().split('\n').map(Number)
}
const mine = (at: number) => execFileSync(ours, [join(root, 'rust/history.git'), ws, String(at)]).toString().trim().split(' ').map(Number)
const same = (who: string, got: number[]) => {
  const want = [...expected].sort((a, b) => b - a)
  const ok = JSON.stringify([...got].sort((a, b) => b - a)) === JSON.stringify(want)
  if (!ok) wrong++
  console.log(ok ? 'same ' : 'DIFFERS', who, got.map(t => t - start).join(' '))
}
const turn = (n: number) => {
  writeFileSync(join(ws, 'home.org'), page(n))
  expected.push(start + n)
  return start + n
}
for (let n = 1; n <= 8; n++) same(n % 2 ? 'Aleph' : 'here', n % 2 ? await theirs(turn(n)) : mine(turn(n)))
// Both at once: this one opens, keeps and closes while Aleph has the folder open.
const at = turn(9)
same('Aleph, with the other inside', await theirs(at, () => { mine(turn(10)) }))
same('here', mine(turn(11)))
same('Aleph', await theirs(turn(12)))
console.log('refs here:', git(['for-each-ref', '--format=%(refname:short)'], join(root, 'rust/history.git')).trim().split('\n').length, 'in Aleph:', git(['for-each-ref', '--format=%(refname:short)'], join(root, 'aleph/history.git')).trim().split('\n').length, 'bundles:', readdirSync(historyBundleDir(ws)).join(' '))
rmSync(root, { recursive: true })
process.exit(wrong ? 1 : 0)
