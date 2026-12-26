// What Aleph writes for its iPhone app from the invented workspaces of the
// tests, for `crates/aleph-core/tests/snapshot.rs` to compare with. Run it as
// `oracle.mts`, with TZ=UTC; a third argument names one folder and prints its
// snapshot.
import { registerHooks } from 'node:module'
import { cpSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'

// The app's window is asked for nowhere here.
registerHooks({
  resolve: (name, context, next) => (name === 'electron' ? { url: 'data:text/javascript,export const BrowserWindow={getAllWindows:()=>[]};export const app={};export const net={};export const shell={};export const dialog={};export const ipcMain={};export const nativeImage={}', shortCircuit: true } : next(name, context)),
})
const main = (p: string) => import(resolve(process.argv[2]!, 'packages/desktop/electron/main', p))
const { openWorkspaceIndex } = await main('open-workspace.ts')
const { loadWorkspace } = await main('org-sync/load.ts')
const { SnapshotWriter } = await main('org-sync/snapshot.ts')
const { snapshotsHere } = await main('org-sync/snapshot-builds.ts')
const { snapshotFormulaReads } = await main('session/copies.ts')
const { FormulaKeeper } = await main('services/formula-kept.ts')
const { hostTimeZone, snapshotProblems } = await import(resolve(process.argv[2]!, 'packages/shared/src/index.ts'))

/** The snapshot Aleph writes of a folder; `to` takes the folder's files as it leaves them. */
async function snapshotOf(from: string, to?: string) {
  const at = mkdtempSync(join(tmpdir(), 'aleph-snapshot-'))
  const folder = join(at, 'folder')
  cpSync(from, folder, { recursive: true })
  rmSync(join(folder, '.aleph', 'snapshot.json'), { force: true })
  const load = (db: unknown, content: string, trash: string) => loadWorkspace(db, content, { trash })
  const opened = openWorkspaceIndex(join(at, 'index'), folder, { load, loadVersion: 'b', zone: hostTimeZone() })
  if (!opened.ok) throw opened.error
  const keeper = new FormulaKeeper()
  const ctx = { db: opened.db, requestOrgSync: () => {}, formulas: keeper }
  keeper.open(ctx)
  await keeper.settled()
  const writer = new SnapshotWriter({ folder, ctx: () => ctx, builds: () => snapshotsHere(folder, () => opened.db), pending: () => false, web: () => ({}), ...snapshotFormulaReads(keeper) })
  writer.saved()
  await writer.finish(60_000)
  writer.close()
  const out = JSON.parse(readFileSync(join(folder, '.aleph', 'snapshot.json'), 'utf8'))
  opened.db.close()
  if (to !== undefined) {
    for (const path of readdirSync(folder, { recursive: true }) as string[]) {
      if (!path.endsWith('.org') && path !== join('.aleph', 'settings.json')) continue
      mkdirSync(dirname(join(to, path)), { recursive: true })
      cpSync(join(folder, path), join(to, path))
    }
  }
  rmSync(at, { recursive: true, force: true })
  for (const problem of snapshotProblems(out)) console.error(problem)
  return out
}

const fixtures = resolve(import.meta.dirname, '../crates/aleph-core/tests/fixtures')
if (process.argv[3] !== undefined) {
  console.log(JSON.stringify(await snapshotOf(resolve(process.argv[3])), null, 1))
} else {
  const { splitText } = await import(resolve(process.argv[2]!, 'packages/org/src/index.ts'))
  const { PHONE_SOURCE } = await import(resolve(process.argv[2]!, 'packages/desktop/test-support/snapshot-workspace.ts'))
  const source = mkdtempSync(join(tmpdir(), 'aleph-phone-'))
  for (const [path, text] of splitText(PHONE_SOURCE, hostTimeZone())) {
    mkdirSync(dirname(join(source, path)), { recursive: true })
    writeFileSync(join(source, path), text)
  }
  // Aleph writes its files anew as it opens them, so both sides read what it left.
  const from = { corpus: join(fixtures, 'corpus'), trails: join(fixtures, 'trails'), phone: source, more: join(fixtures, 'more'), sample: resolve(fixtures, '../../../../sample') }
  for (const [name, folder] of Object.entries(from)) {
    const to = join(fixtures, 'snapshots', name)
    rmSync(to, { recursive: true, force: true })
    const s = await snapshotOf(folder, to)
    writeFileSync(join(to, 'snapshot.json'), `${JSON.stringify({ ...s, writtenAt: 0 })}\n`)
    console.log(`${name}: ${Object.keys(s.nodes).length} nodes`)
  }
  rmSync(source, { recursive: true, force: true })
}
process.exit(0)
