import { Play, Square, Trash2 } from 'lucide-react'
import { useEffect, useState, type ReactNode } from 'react'
import { ask, Button, Card, cn, DeltaText, IconButton, Note, Page, Segmented, Select, Table, Td, Th, Tr } from '@/components/ui'
import { rich, useI18n } from '@/i18n'
import { delta, previous } from '@/lib/compare'
import { ago, dateTime, mem } from '@/lib/format'
import { api, errorText, useApi } from '@/lib/ipc'
import { metricText } from '@/lib/measure'
import { useJob } from '@/lib/job'
import { useStore } from '@/lib/store'
import { toast } from '@/lib/toast'
import type { BenchEntry, BenchId, BenchSetup, BenchStatus } from '@/types/ipc'
import { BENCHES, BENCH_IDS, headline, metric, shortName } from './meta'
import { jobOf, prefs, setPrefs as set, systemDrive, type Prefs } from './prefs'
import { AiTable, DiskGrid, FrameView, MemoryView, MetricList, Progress } from './views'

export default function BenchmarksPage() {
  const { t } = useI18n()
  const job = useJob('bench.status', 'bench.start', 'bench.stop', 330)
  const results = useApi('bench.results')
  const setup = useApi('bench.setup')
  const p = useStore(prefs)
  const [picked, setPicked] = useState<number | null>(null)
  const s = job.data
  const current = job.running ? (s?.id ?? null) : null

  // Shows the running test when the screen opens and fetches the history when one ends.
  useEffect(() => {
    if (current) set({ tab: current })
  }, [current])
  const done = s?.result?.ts
  const { refresh } = results
  useEffect(() => {
    if (done) void refresh()
  }, [done, refresh])

  const all = results.data ?? []
  const list = all.filter((e) => e.id === p.tab)
  const entry = list.find((e) => e.ts === picked) ?? list.at(-1) ?? null
  const live = current === p.tab && s ? s : null
  const drive = systemDrive(setup.data, p.drive)

  const start = async () => {
    setPicked(null)
    const args = jobOf(p.tab, p, drive)
    if ((await job.start(args)) && args.id === 'scene' && import.meta.env.DEV && !window.__TAURI_INTERNALS__) {
      window.open(`/?lab=${encodeURIComponent(JSON.stringify({ view: 'bench', device: null, options: args }))}`)
    }
  }
  const remove = async (e: BenchEntry) => {
    const ok = await ask({ title: t('bench.deleteTitle'), body: t('bench.deleteBody', { name: t(BENCHES[e.id].title), when: dateTime(e.ts) }), confirm: t('common.delete'), danger: true })
    if (!ok) return
    await api('bench.deleteResult', { ts: e.ts }).catch((err: unknown) => toast.error(errorText(err)))
    await refresh()
  }

  return (
    <Page title={t('nav.bench.benchmarks.title')} subtitle={t('bench.subtitle')}>
      <div role="tablist" aria-label={t('bench.tests')} className="grid grid-cols-3 gap-3 xl:grid-cols-6">
        {BENCH_IDS.map((id) => (
          <Tile key={id} id={id} last={all.findLast((e) => e.id === id)} selected={p.tab === id} running={current === id} onSelect={() => (setPicked(null), set({ tab: id }))} />
        ))}
      </div>
      <Card>
        <div className={cn('grid gap-7', wide(p.tab) ? 'xl:grid-cols-[minmax(0,1fr)_300px]' : 'lg:grid-cols-[minmax(0,1fr)_300px]')}>
          <div className="flex min-w-0 flex-col gap-4">
            <View id={p.tab} entry={entry} before={entry && previous(list, entry)} live={live} frame={s?.id === p.tab ? s.frame : 0} />
            {live && <Progress s={live} />}
            {!job.running && s?.id === p.tab && s.error && <Note tone="crit">{s.error}</Note>}
            {!job.running && s?.id === p.tab && s.stopped && <Note>{t('bench.stopped')}</Note>}
          </div>
          <div className={cn('flex flex-col gap-5', wide(p.tab) && 'max-xl:order-first')}>
            <p className="text-[13px] leading-5 text-mute">{t(BENCHES[p.tab].about)}</p>
            <Options p={p} setup={setup.data} drive={drive} disabled={job.running} />
            {live ? (
              <Button variant="danger" icon={Square} onClick={() => void job.stop()}>
                {t('common.stop')}
              </Button>
            ) : (
              <Button variant="primary" icon={Play} busy={job.busy} disabled={job.running || (needsDrive(p.tab) && !drive)} onClick={() => void start()} {...(job.running && current ? { tip: t('bench.waitFor', { name: t(BENCHES[current].title) }) } : {})}>
                {t('common.start')}
              </Button>
            )}
            <Numbers live={live} entry={entry} before={entry && previous(list, entry)} />
          </div>
        </div>
      </Card>
      {list.length > 0 && <History id={p.tab} list={list} shown={live ? null : (entry?.ts ?? null)} onPick={setPicked} onRemove={(e) => void remove(e)} />}
    </Page>
  )
}

/** The table of the models and the one of the drive need the whole width of the smallest window. */
const wide = (id: BenchId) => id === 'ai' || id === 'disk'

const needsDrive = (id: BenchId) => id === 'memory' || id === 'disk'

function Tile({ id, last, selected, running, onSelect }: { id: BenchId; last: BenchEntry | undefined; selected: boolean; running: boolean; onSelect: () => void }) {
  const { t } = useI18n()
  const { title, icon: Icon } = BENCHES[id]
  const main = last && headline(last)
  return (
    <button
      type="button"
      role="tab"
      aria-selected={selected}
      onClick={onSelect}
      className={cn('card-surface flex min-w-0 flex-col items-start gap-2 p-4 text-left transition-colors', selected ? 'border-line-strong bg-pill' : 'hover:border-line-strong')}
    >
      <span className="flex w-full items-center gap-2 text-[13px] text-mute">
        <Icon size={16} strokeWidth={1.75} aria-hidden />
        <span className={cn('truncate', selected && 'text-ink')}>{t(title)}</span>
      </span>
      <span className={cn('num text-[17px] leading-6 font-semibold', !main && 'font-normal text-mute')}>{running ? t('bench.running') : main ? metricText(main) : '—'}</span>
      <span className="text-[12px] text-mute">{running ? t('bench.inProgress') : last ? ago(last.ts) : t('bench.never')}</span>
    </button>
  )
}

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div>
      <div className="mb-1.5 text-[13px] text-mute">{label}</div>
      {children}
    </div>
  )
}

function Options({ p, setup, drive, disabled }: { p: Prefs; setup: BenchSetup | undefined; drive: string; disabled: boolean }) {
  const { t } = useI18n()
  const drives = (setup?.drives ?? []).map((d) => ({ value: d.letter, label: t('bench.driveOption', { letter: d.letter, name: d.label || d.model || t('usage.disk'), free: mem(d.free) }) }))
  const pick = (
    <Field label={t('bench.drive')}>
      <Select className="w-full" label={t('bench.drive')} options={drives} value={drive} disabled={disabled || !drives.length} onChange={(v) => set({ drive: v })} />
    </Field>
  )
  const body = () => {
    switch (p.tab) {
      case 'render':
        return (
          <>
            <Field label={t('bench.cores')}>
              <Segmented
                label={t('bench.cores')}
                value={p.mode}
                onChange={(mode) => set({ mode })}
                options={[
                  { value: 'both', label: t('bench.coresBoth') },
                  { value: 'multi', label: t('bench.coresAll') },
                  { value: 'single', label: t('bench.coresOne') },
                ]}
              />
            </Field>
            <Field label={p.mode === 'both' ? t('bench.eachPart') : t('common.duration')}>
              <Segmented
                label={t('common.duration')}
                value={p.seconds}
                onChange={(seconds) => set({ seconds })}
                options={[
                  { value: 15, label: '15 s' },
                  { value: 60, label: '1 min' },
                  { value: 600, label: '10 min', tip: t('bench.longTip') },
                ]}
              />
            </Field>
          </>
        )
      case 'scene':
        return (
          <>
            <Field label={t('system.resolution')}>
              <Segmented
                label={t('system.resolution')}
                value={p.height}
                onChange={(height) => set({ height })}
                options={[
                  { value: 720, label: '720p' },
                  { value: 1080, label: '1080p' },
                  { value: 1440, label: '1440p' },
                  { value: 2160, label: '4K' },
                ]}
              />
            </Field>
            <Field label={t('estimate.quality')}>
              <Segmented
                label={t('estimate.quality')}
                value={p.quality}
                onChange={(quality) => set({ quality })}
                options={[
                  { value: 'low', label: t('estimate.low') },
                  { value: 'medium', label: t('estimate.medium') },
                  { value: 'high', label: t('estimate.high') },
                  { value: 'ultra', label: t('estimate.ultra') },
                ]}
              />
            </Field>
            <Field label={t('common.duration')}>
              <Segmented
                label={t('common.duration')}
                value={p.sceneSeconds}
                onChange={(sceneSeconds) => set({ sceneSeconds })}
                options={[
                  { value: 15, label: '15 s' },
                  { value: 30, label: '30 s' },
                  { value: 60, label: '1 min' },
                ]}
              />
            </Field>
          </>
        )
      case 'physics':
        return (
          <Field label={t('bench.particles')}>
            <Segmented
              label={t('bench.particles')}
              value={p.grains}
              onChange={(grains) => set({ grains })}
              options={[
                { value: 250_000, label: t('bench.p250') },
                { value: 500_000, label: t('bench.p500') },
                { value: 1_000_000, label: t('bench.p1000') },
              ]}
            />
          </Field>
        )
      case 'memory':
        return pick
      case 'disk':
        return (
          <>
            {pick}
            <Field label={t('bench.fileSize')}>
              <Segmented
                label={t('bench.fileSize')}
                value={p.sizeMb}
                onChange={(sizeMb) => set({ sizeMb })}
                options={[
                  { value: 256, label: '256 MB' },
                  { value: 1024, label: '1 GB' },
                  { value: 4096, label: '4 GB', tip: t('bench.bigFileTip') },
                ]}
              />
            </Field>
          </>
        )
      case 'ai':
        return setup && <p className="text-[13px] text-mute">{setup.gpu ? t('bench.cardTested', { name: setup.gpu }) : t('bench.noCard')}</p>
    }
  }
  return (
    <fieldset disabled={disabled} className="flex flex-col gap-4 disabled:opacity-60">
      {body()}
    </fieldset>
  )
}

/** Main area: image, curve or table, depending on the test. */
function View({ id, entry, before, live, frame }: { id: BenchId; entry: BenchEntry | null; before: BenchEntry | null; live: BenchStatus | null; frame: number }) {
  const { t } = useI18n()
  switch (id) {
    case 'render':
    case 'physics':
      return <FrameView version={frame}>{live ? t('bench.firstFrame') : id === 'render' ? t('bench.renderEmpty') : t('bench.physicsEmpty')}</FrameView>
    case 'memory':
      return <MemoryView points={live ? live.curve : (entry?.curve ?? [])} metrics={live ? live.live : (entry?.metrics ?? [])} before={live ? null : before} />
    case 'disk':
      return <DiskGrid metrics={live ? live.live : (entry?.metrics ?? [])} before={live ? null : before} active={live?.live.at(-1)?.id} />
    case 'ai':
      if (!live && entry?.models?.length) return <AiTable models={entry.models} />
      return <Blank>{live ? t('bench.aiMeasuring') : t('bench.aiEmpty')}</Blank>
    case 'scene':
      return <SceneView entry={entry} before={before} live={live} />
  }
}

function Blank({ children }: { children: ReactNode }) {
  return <div className="flex min-h-[260px] flex-1 items-center justify-center rounded-lg bg-track px-8 text-center text-[13.5px] text-mute">{children}</div>
}

function SceneView({ entry, before, live }: { entry: BenchEntry | null; before: BenchEntry | null; live: BenchStatus | null }) {
  const { t } = useI18n()
  if (!live && !entry) return <Blank>{t('bench.sceneEmpty')}</Blank>
  const m = live ? live.live[0] : metric(entry!.metrics, 'fps')
  const low = live ? undefined : metric(entry!.metrics, 'low1')
  const old = before && metric(before.metrics, 'fps')
  return (
    <div className="flex min-h-[260px] flex-1 flex-col items-center justify-center rounded-lg bg-track px-8 text-center">
      <div className="num text-[64px] leading-[72px] font-semibold tracking-[-0.03em]">{m ? metricText({ ...m, unit: '' }) : '—'}</div>
      <div className="mt-1 text-[14px] text-mute">{live ? t('bench.fpsNow') : t('estimate.average')}</div>
      {low && (
        <div className="num mt-4 text-[13.5px] text-mute">
          {rich(m && old ? 'bench.lowAndDelta' : 'bench.low', {
            low: <span className="font-medium text-ink">{metricText(low)}</span>,
            delta: m && old && <DeltaText value={delta(m.value, old.value, false)} />,
          })}
        </div>
      )}
      {!live && entry && (
        <div className="mt-1 text-[13px] text-mute">
          {entry.config}
          {entry.gpu && t('bench.onGpu', { name: entry.gpu })}
        </div>
      )}
    </div>
  )
}

/** Memory and disk show their numbers in the main area. */
const inView = (id: BenchId) => id === 'memory' || id === 'disk'

function Numbers({ live, entry, before }: { live: BenchStatus | null; entry: BenchEntry | null; before: BenchEntry | null }) {
  const { t } = useI18n()
  if (live) {
    return inView(live.id!) || !live.live.length ? null : <MetricList metrics={live.live} before={null} />
  }
  if (!entry) return null
  return (
    <div>
      <div className="mb-1 flex items-baseline justify-between gap-3">
        <span className="font-medium">{entry.config}</span>
        <span className="shrink-0 text-[12.5px] text-mute" data-tip={dateTime(entry.ts)}>
          {ago(entry.ts)}
        </span>
      </div>
      {!inView(entry.id) && <MetricList metrics={entry.metrics} before={before} />}
      {before && <p className="mt-2 text-[12.5px] text-mute">{t('bench.comparedWith', { when: dateTime(before.ts) })}</p>}
    </div>
  )
}

/** In a window of 960 px, four numbers would leave no room for the date. The details of a result have all of them. */
const narrow = (column: number) => (column > 1 ? 'max-lg:hidden' : undefined)

function History({ id, list, shown, onPick, onRemove }: { id: BenchId; list: BenchEntry[]; shown: number | null; onPick: (ts: number) => void; onRemove: (e: BenchEntry) => void }) {
  const { t } = useI18n()
  const cols = BENCHES[id].columns.filter((c) => list.some((e) => metric(e.metrics, c)))
  return (
    <Card title={t('common.history')} subtitle={t('bench.historyHint')}>
      <Table className="max-h-[420px]">
        <thead>
          <tr>
            <Th>{t('common.when')}</Th>
            {cols.map((c, i) => (
              <Th key={c} right className={narrow(i)}>
                {shortName(c)}
              </Th>
            ))}
            <Th right>{t('bench.change')}</Th>
            <Th aria-label={t('common.actions')} />
          </tr>
        </thead>
        <tbody>
          {[...list].reverse().map((e) => {
            const old = previous(list, e)
            const main = headline(e)
            const was = main && old && metric(old.metrics, main.id)
            return (
              <Tr key={e.ts} selected={e.ts === shown} onClick={() => onPick(e.ts)}>
                <Td className="num" grow sub={e.config}>
                  {dateTime(e.ts)}
                </Td>
                {cols.map((c, i) => {
                  const m = metric(e.metrics, c)
                  return (
                    <Td key={c} right className={cn(!m && 'text-mute', narrow(i))}>
                      {m ? metricText(m) : '—'}
                    </Td>
                  )
                })}
                <Td right>{main && was ? <DeltaText value={delta(main.value, was.value, main.lower)} tip={t('bench.metricBefore', { name: main.label, v: metricText(was) })} /> : <span className="text-mute">—</span>}</Td>
                <Td right className="w-10">
                  <IconButton
                    icon={Trash2}
                    label={t('bench.deleteResult')}
                    onClick={(ev) => {
                      ev.stopPropagation()
                      onRemove(e)
                    }}
                  />
                </Td>
              </Tr>
            )
          })}
        </tbody>
      </Table>
    </Card>
  )
}
