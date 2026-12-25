// What Aleph reads in a date typed in words, and where a repeating stamp goes
// when its task is done, for crates/aleph-core/tests/dates.rs to compare with.
//
//   cd ALEPH/packages/desktop && node_modules/.bin/tsx THIS/tools/dates.mts ALEPH > THIS/crates/aleph-core/tests/fixtures/dates.json

const aleph = process.argv[2]
const { parseNaturalDate, parseNaturalRepeat } = await import(`${aleph}/packages/desktop/src/lib/natural-dates.ts`)
const { formatDateValue, formatOrgDate, formatRepeater, repeatOrgDates, readTypedTime, setRepeater, parseOrgDate, repeaterOf, repeaterWords } = await import(`${aleph}/packages/shared/src/date-value.ts`)

const days = [
  'today', 'tomorrow', 'yesterday', 'Tomorrow', 'friday', 'fri', 'wednesday', 'next friday', 'next wednesday', 'this friday', 'last friday', 'next week', 'next month', 'next year',
  'last week', 'in 3 days', 'in 2 weeks', 'in a week', 'in 1 month', 'in 2 months', 'in a year', '3 days ago', '2 weeks ago', 'a week ago',
  '2026-10-02', '3/11', '3/11/2026', '03/11/27', '3.11.2026', '31/02/2026', '12 october', 'october 12', 'oct 12', '12 oct', 'oct 12th', '12th october', '12th of october', '12 october 2027', 'october 12, 2027', 'october 12 2027',
  'october 2012', 'march', 'march planning', 'friday lunch', '12', '1', '', 'may 5', '5 may', 'sunday', 'monday', '1 january', 'january 1',
  'amanhã', 'amanha', 'hoje', 'ontem', 'sexta', 'segunda', 'próxima sexta', 'sexta que vem', 'depois de amanhã', 'daqui a 3 dias', 'em 2 semanas', 'semana que vem', '12 de outubro', '12 outubro', '12 de outubro de 2027',
]
const times = [
  'tomorrow 3pm', 'tomorrow at 3pm', 'tomorrow 15:00', 'tomorrow at 15:30', 'friday 2:30pm', 'next friday 2pm-3pm', 'tomorrow 14:00-15:30', 'tomorrow 14:00 - 15:30', 'tomorrow 15h', 'tomorrow 15h30', 'amanhã 15h', 'amanhã às 15h', 'sexta 14h-15h30',
  'oct 12 1pm', '12 october 13:00', '2026-10-02 14:00', '3pm', '15:00', '15h', '3pm tomorrow', 'today 12am', 'today 12pm', 'tomorrow 9am to 11am', 'tomorrow from 9am to 11am', 'tomorrow noon', 'tomorrow 25:00',
]
const spans = ['12 october - 15 october', '12-15 october', 'october 12 - 15', 'oct 12 - oct 15', 'friday to sunday', 'tomorrow to friday', '2026-10-02 to 2026-10-05', '3/11 - 5/11', '12 to 15 october']
const refs = ['2026-03-18T10:00:00', '2026-10-12T09:30:00', '2026-12-31T23:10:00', '2026-10-16T16:00:00']
const typed = refs.map((now) => ({
  now,
  reads: Object.fromEntries([...days, ...times, ...spans].map((t) => {
    const v = parseNaturalDate(t, new Date(now))
    return [t, v === null ? null : formatDateValue(v)]
  })),
}))

const repeats = Object.fromEntries(
  ['every week', 'tomorrow every 2 weeks', 'friday 3pm every month', 'every 3 days', 'todas as semanas', 'amanhã todos os dias', 'de 2 em 2 semanas', 'a cada 3 dias', 'every 0 days', 'every friday', 'tomorrow', 'every year 12 october']
    .map((t) => { const r = parseNaturalRepeat(t); return [t, [r.rest, r.repeat === null ? null : formatRepeater(r.repeat)]] }),
)

const stamps = [
  '<2026-10-02 Fri +1w>', '<2026-10-02 Fri ++1w>', '<2026-10-02 Fri .+1w>', '<2026-10-02 Fri 14:00 +2d>', '<2026-10-02 Fri 14:00-15:30 ++1d -2d>', '<2026-01-31 Sat +1m>', '<2024-02-29 Thu +1y>', '<2026-10-02 Fri +0d>',
  '<2026-10-02 Fri 22:00 +5h>', '<2026-10-02 Fri 22:00 .+5h>', '<2026-10-02 Fri +5h>', '<2026-10-02 Fri +48h>', '<2026-10-02 Fri 22:00 +1w>--<2026-10-03 Sat 01:00>', '<2026-10-02 Fri 22:00-23:00 +3h>', '<2026-10-02 Fri>', '[2026-10-02 Fri +1w]',
  'SCHEDULED: <2026-10-02 Fri +1w> DEADLINE: <2026-10-05 Mon>', 'Call on <2026-10-02 Fri +1w> or <2026-10-09 Fri +1w>', '<2026-02-30 Mon +1w>', '<2026-10-02 +1w>', '<2026-10-02 sex. ++2w/4w>', '<2026-10-02 Fri 9:05 +1d>', '<2026-10-02 Fri +1w >',
]
const moved = refs.map((now) => ({ now, to: Object.fromEntries(stamps.map((s) => [s, repeatOrgDates(s, new Date(now))])) }))
const clock = Object.fromEntries(['14:00', '14.00', '14', '1430', '14h', '14h30', '2pm', '2:30 pm', '12am', '12pm', '13:', '13:3', '24:00', '9', '930', 'x', '', '13pm', '7:5pm'].map((t) => { const r = readTypedTime(t); return [t, r === null ? null : [r.h, r.min]] }))
const cookies = [['+1w -2d', '+2w'], ['-2d', '+1m'], ['+1w -2d', ''], ['', '+1d'], ['++1w', '']].map(([c, r]) => [c, r, setRepeater(c, r)])
const words = Object.fromEntries(['+1w', '+2w', '++1d', '.+3m', '+0d', '-2d', '+1y'].map((c) => { const r = repeaterOf(c); return [c, r === null ? null : repeaterWords(r)] }))
const org = Object.fromEntries(['2026-10-08', '2026-10-08T14:00', '2026-10-08T14:00/2026-10-08T15:30', '2026-10-08/2026-10-10', '2026-10-08T22:00/2026-10-09T01:00', '2026-10-10/2026-10-08'].map((v) => {
  const [a, b] = v.split('/').map((p) => { const [d, t] = p.split('T'); const [y, m, dd] = d.split('-').map(Number); return { y, m, d: dd, time: t === undefined ? null : { h: Number(t.slice(0, 2)), min: Number(t.slice(3)) } } })
  const text = formatOrgDate({ start: a, end: b ?? null }, '+1w')
  return [v, [text, formatDateValue(parseOrgDate(text)!.value)]]
}))
console.log(JSON.stringify({ typed, repeats, moved, clock, cookies, words, org }, null, 1))
