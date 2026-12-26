import { Gauge, Play, Square } from 'lucide-react'
import { useEffect, useMemo, useState } from 'react'
import { Badge, Button, Card, Empty, Fold, Folds, Meter, Note, Page, Resolve, Segmented, Select, Table, Td, Th, Toggle, Tr } from '@/components/ui'
import { useI18n } from '@/i18n'
import { useConfig } from '@/lib/app'
import { ago, list, money, num, watts } from '@/lib/format'
import { useApi, type Query } from '@/lib/ipc'
import { useJob, type Job } from '@/lib/job'
import { metricText } from '@/lib/measure'
import { go } from '@/lib/nav'
import { persisted, useStore } from '@/lib/store'
import type { AiBench, AiCache, AiRun, RuntimeId } from '@/types/ai'
import type { AiBackend, BenchEntry } from '@/types/ipc'
import { ContextView, cost, HeatView, RunLine, SpeedView } from './BenchViews'
import { cacheName, kilo, tokens } from './format'
import { History } from './History'
import { bound, engineOf, shown, unread } from './runs'
import { RuntimeBar } from './RuntimeBar'
import { firstOf, listed, useRuntime } from './runtimes'
import { AiTerm, BACKENDS, Field, ModelSelect, useAiSettings, useEngine } from './shared'

const KINDS = ['speed', 'context', 'sustained'] as const
type Kind = AiRun['kind']

const prefs = persisted('aiBench', {
  kind: 'speed' as Kind,
  model: null as string | null,
  /** The model of each one of the other programs. */
  models: {} as Partial<Record<RuntimeId, string>>,
  /** `''` = the best one, `'all'` = one after the other. */
  engine: '' as AiBackend | '' | 'all',
  flash: true,
  cache: 'f16' as AiCache,
  full: false,
  largest: 16384,
  minutes: 5,
  /** The options that few people change. */
  more: false,
})
const set = (p: Partial<ReturnType<typeof prefs.get>>) => prefs.set((s) => ({ ...s, ...p }))

export default function BenchPage() {
  const { t } = useI18n()
  const runs = useApi('ai.runs')
  const job = useJob('ai.bench', 'ai.benchStart', 'ai.benchStop', 500)
  const [picked, setPicked] = useState<string | null>(null)
  const show = (r: AiRun) => {
    set({ kind: r.kind })
    setPicked(r.id)
  }
  return (
    <Page title={t('ai.bench.title')} subtitle={t('ai.bench.subtitle')}>
      <RuntimeBar locked={job.running} />
      <Test job={job} runs={runs} picked={picked} setPicked={setPicked} />
      <Folds>
        {(runs.data?.length ?? 0) > 0 && (
          <Fold id="history" title={t('ai.hist.title')} hint={t('ai.hist.hint', { n: runs.data!.length })}>
            <History runs={runs.data!} shown={picked} onShow={show} refresh={runs.refresh} />
          </Fold>
        )}
        <Fold id="memories" title={t('ai.mem.title')} hint={t('ai.mem.hint')}>
          <Memories />
        </Fold>
        <Fold id="efficiency" title={t('ai.eff.title')} hint={t('ai.eff.hint')}>
          <Efficiency runs={runs.data ?? []} />
        </Fold>
      </Folds>
    </Page>
  )
}

function Test({ job, runs, picked, setPicked }: { job: Job<AiBench>; runs: Query<AiRun[]>; picked: string | null; setPicked: (id: string | null) => void }) {
  const { t } = useI18n()
  const p = useStore(prefs)
  const settings = useAiSettings()
  const engine = useEngine()
  const runtime = useRuntime()
  // Without another program, the test is with a file, in the llama.cpp of alkaline.
  const other = runtime !== null && runtime.id !== 'llama' ? runtime : null
  const s = job.data
  const running = job.running
  // Shows the running test when the screen opens, and brings the history up to date when one ends.
  const kind = running ? s?.kind : null
  useEffect(() => {
    if (kind) set({ kind })
  }, [kind])
  const saved = s?.saved.length ?? 0
  const { refresh } = runs
  useEffect(() => {
    void refresh()
  }, [saved, running, refresh])

  const file = p.model ?? settings?.server.model ?? null
  const theirs = other ? listed(other) : []
  const chosen = other && p.models[other.id]
  const model = !other ? file : theirs.some((m) => m.model === chosen) ? chosen! : (firstOf(other)?.model ?? null)
  const ready = other ? other.state === 'on' : engine.ready
  const mine = running && s?.kind === p.kind
  const run = mine ? s!.run : shown(runs.data ?? [], p.kind, picked)
  const start = async () => {
    if (!settings || !model) return
    setPicked(null)
    const common = { kind: p.kind, full: p.full, largest: p.largest, minutes: p.minutes }
    if (other) {
      await job.start({ ...common, runtime: other.id, model, options: settings.server })
      return
    }
    const same = model === settings.server.model
    const backend = p.engine === '' || p.engine === 'all' ? null : p.engine
    await job.start({
      ...common,
      options: { ...settings.server, model, flash: p.flash, cache: p.flash ? p.cache : 'f16', backend, ...(!same && { gpuLayers: null, cpuMoe: null }) },
      backends: p.kind === 'speed' && p.engine === 'all' ? engine.builds : [],
    })
  }
  const off = running || !settings
  return (
    <Card
      title={t('ai.bench.card')}
      info={`${t('ai.bench.cardAbout')} ${t(`ai.bench.${p.kind}About`)}`}
      action={<Segmented label={t('ai.bench.kinds')} value={p.kind} onChange={(kind) => (setPicked(null), set({ kind }))} options={KINDS.map((k) => ({ value: k, label: t(`ai.bench.${k}`) }))} />}
    >
      <div className="grid gap-8 xl:grid-cols-[minmax(0,1fr)_280px]">
        <div className="flex min-w-0 flex-col gap-5">
          {mine && s && <Running s={s} />}
          {!running && s?.kind === p.kind && <Ended s={s} />}
          {run ? (
            <>
              <RunLine r={run} />
              {p.kind === 'speed' && <SpeedView r={run} running={mine} />}
              {p.kind === 'context' && <ContextView r={run} running={mine} />}
              {p.kind === 'sustained' && <HeatView r={run} running={mine} />}
              {p.kind === 'speed' && (s?.saved.length ?? 0) > 1 && <Engines runs={(runs.data ?? []).filter((r) => s!.saved.includes(r.id))} onShow={setPicked} shown={run.id} />}
            </>
          ) : (
            !running && (
              <Empty icon={Gauge} title={t('ai.bench.none')}>
                {t('ai.bench.noneHint')}
              </Empty>
            )
          )}
        </div>
        <div className="flex flex-col gap-4">
          <Field label={t('ai.calc.model')}>
            {other ? (
              <Select
                label={t('ai.calc.model')}
                className="w-full"
                disabled={off || !theirs.length}
                value={model ?? ''}
                onChange={(m) => set({ models: { ...p.models, [other.id]: m } })}
                options={theirs.length ? theirs.map((m) => ({ value: m.model, label: m.label })) : [{ value: model ?? '', label: model ?? t('ai.to.none') }]}
              />
            ) : (
              <ModelSelect label={t('ai.calc.model')} value={file} disabled={off} onChange={(model) => set({ model })} />
            )}
          </Field>
          {p.kind === 'context' && (
            <Field label={t('ai.bench.largest')}>
              <Segmented label={t('ai.bench.largest')} value={p.largest} onChange={(largest) => set({ largest })} options={[4096, 8192, 16384, 32768].map((v) => ({ value: v, label: kilo(v), disabled: off }))} />
            </Field>
          )}
          {p.kind === 'sustained' && (
            <Field label={t('ai.bench.minutes')}>
              <Segmented label={t('ai.bench.minutes')} value={p.minutes} onChange={(minutes) => set({ minutes })} options={[2, 5, 10, 20].map((n) => ({ value: n, label: t('ai.bench.min', { n }), disabled: off }))} />
            </Field>
          )}
          {running ? (
            <Button variant="danger" icon={Square} onClick={() => void job.stop()}>
              {t('common.stop')}
            </Button>
          ) : (
            <Button variant="primary" icon={Play} busy={job.busy} disabled={!model || !ready || !settings} onClick={() => void start()}>
              {t('common.start')}
            </Button>
          )}
          <button type="button" className="self-start text-[13px] text-mute hover:text-ink" aria-expanded={p.more} onClick={() => set({ more: !p.more })}>
            {p.more ? t('ai.common.lessOptions') : t('ai.common.options')}
          </button>
          {p.more && !other && (
            <>
              <Field label={t('ai.bench.engine')}>
                <Select
                  label={t('ai.bench.engine')}
                  className="w-full"
                  disabled={off}
                  value={p.engine === 'all' && (p.kind !== 'speed' || engine.builds.length < 2) ? '' : p.engine}
                  onChange={(engine) => set({ engine })}
                  options={[
                    { value: '' as typeof p.engine, label: t('ai.server.best') },
                    ...engine.builds.map((b) => ({ value: b as typeof p.engine, label: BACKENDS[b] })),
                    ...(p.kind === 'speed' && engine.builds.length > 1 ? [{ value: 'all' as typeof p.engine, label: t('ai.bench.every') }] : []),
                  ]}
                />
              </Field>
              <div className="flex items-center justify-between gap-3 text-[13px]">
                <AiTerm k="flash" />
                <Toggle label={t('ai.term.flash.name')} checked={p.flash} disabled={off} onChange={(flash) => set({ flash })} />
              </div>
              <div className="flex items-center justify-between gap-3 text-[13px]">
                <AiTerm k="kv" />
                <Segmented label={t('ai.term.kv.name')} value={p.flash ? p.cache : 'f16'} onChange={(cache) => set({ cache })} options={(['f16', 'q8', 'q4'] as const).map((v) => ({ value: v, label: cacheName(v), disabled: off || (v !== 'f16' && !p.flash) }))} />
              </div>
            </>
          )}
          {p.more && p.kind === 'speed' && (
            <div className="flex items-center justify-between gap-3 text-[13px]">
              <span tabIndex={0} data-tip={t('ai.bench.fullTip')} className="underline decoration-faint decoration-dotted underline-offset-[3px]">
                {t('ai.bench.full')}
              </span>
              <Toggle label={t('ai.bench.full')} checked={p.full} disabled={off} onChange={(full) => set({ full })} />
            </div>
          )}
          {p.more && other && <p className="text-[12.5px] text-mute">{t(other.id === 'ollama' ? 'ai.bench.theirsOllama' : 'ai.bench.theirs', { name: other.name })}</p>}
        </div>
      </div>
    </Card>
  )
}

function Running({ s }: { s: AiBench }) {
  const { t } = useI18n()
  return (
    <div role="status">
      <div className="num mb-2 flex justify-between gap-4 text-[13px] text-mute">
        <span className="truncate">{s.step}</span>
        <span className="shrink-0">{s.live !== null ? t('ai.bench.now', { speed: tokens(s.live) }) : `${num((s.done / Math.max(1, s.total)) * 100)}%`}</span>
      </div>
      <Meter label={t('bench.progress')} value={s.done} max={Math.max(1, s.total)} />
    </div>
  )
}

/** What the last test left to say. */
function Ended({ s }: { s: AiBench }) {
  const { t } = useI18n()
  return (
    <>
      {s.error && <Note tone="crit">{s.error}</Note>}
      {s.stopped && <Note>{t('ai.bench.stopped')}</Note>}
      {s.notes.map((n) => (
        <Note key={n} tone="warn">
          {n}
        </Note>
      ))}
    </>
  )
}

/** The results of a test that went through more than one engine. */
function Engines({ runs, shown, onShow }: { runs: AiRun[]; shown: string; onShow: (id: string) => void }) {
  const { t } = useI18n()
  const best = Math.max(...runs.map((r) => r.speed.tg128 ?? 0))
  return (
    <div className="border-t border-line-soft pt-4">
      <h3 className="mb-1 font-medium">{t('ai.run.engines')}</h3>
      <Table>
        <tbody>
          {runs.map((r) => (
            <Tr key={r.id} selected={r.id === shown} onClick={() => onShow(r.id)} className="cursor-pointer">
              <Td className="font-medium">{r.label}</Td>
              <Td>{r.speed.tg128 === best && <Badge>{t('ai.run.best')}</Badge>}</Td>
              <Td right>
                <span className="text-mute">{t('ai.m.writing')}</span> {r.speed.tg128 === null ? '—' : tokens(r.speed.tg128)}
              </Td>
              <Td right>
                <span className="text-mute">{t('ai.m.reading')}</span> {r.speed.pp512 === null ? '—' : tokens(r.speed.pp512)}
              </Td>
            </Tr>
          ))}
        </tbody>
      </Table>
    </div>
  )
}

const MEMORIES = ['vram', 'ram', 'up', 'down'] as const
/** File used to turn bandwidth into tokens. */
const EXAMPLE_GB = 5

/** The memory benchmark, the same one of the Benchmarks tab. */
function Memories() {
  const { t } = useI18n()
  const job = useJob('bench.status', 'bench.start', 'bench.stop', 330)
  const results = useApi('bench.results')
  const s = job.data
  const mine = job.running && s?.id === 'ai'
  const { refresh } = results
  const done = s?.result?.ts
  useEffect(() => {
    if (done) void refresh()
  }, [done, refresh])
  const last = (results.data ?? []).findLast((e: BenchEntry) => e.id === 'ai')
  const value = (id: string) => (mine ? s!.live : last?.metrics)?.find((m) => m.id === id)
  return (
    <Card
      title={t('ai.mem.title')}
      info={t('ai.mem.about')}
      action={
        <Button size="sm" icon={Gauge} busy={mine || job.busy} disabled={job.running} onClick={() => void job.start({ id: 'ai' })}>
          {t('ai.mem.measure')}
        </Button>
      }
    >
      <Resolve q={results}>
        {() => (
          <>
            <Table>
              <thead>
                <tr>
                  <Th>{t('ai.mem.which')}</Th>
                  <Th right>{t('ai.mem.speed')}</Th>
                  <Th right data-tip={t('ai.mem.ceilingTip')}>
                    {t('ai.mem.ceiling')}
                  </Th>
                </tr>
              </thead>
              <tbody>
                {MEMORIES.map((id) => {
                  const m = value(id)
                  return (
                    <Tr key={id}>
                      <Td>
                        <div className="font-medium">{t(`ai.mem.${id}`)}</div>
                        <div className="text-[12.5px] text-mute">{t(`ai.mem.${id}About`)}</div>
                      </Td>
                      <Td right className="font-semibold">
                        {m ? metricText(m) : '—'}
                      </Td>
                      <Td right className="text-mute">
                        {/* The way back only carries results between the layers. */}
                        {m && id !== 'down' ? t('ai.mem.upTo', { speed: tokens(m.value / EXAMPLE_GB) }) : '—'}
                      </Td>
                    </Tr>
                  )
                })}
              </tbody>
            </Table>
            {!job.running && s?.id === 'ai' && s.error && (
              <div className="mt-3">
                <Note tone="crit">{s.error}</Note>
              </div>
            )}
            <p className="mt-3 text-[13px] text-mute">{mine ? s!.phase : last ? t('ai.mem.when', { when: ago(last.ts) }) : t('ai.mem.none')}</p>
          </>
        )}
      </Resolve>
    </Card>
  )
}

/** Tokens per watt and what they cost, for each model and engine already measured. */
function Efficiency({ runs }: { runs: AiRun[] }) {
  const { t } = useI18n()
  const price = useConfig()?.kwhPrice ?? 0
  const rows = useMemo(() => {
    const last = new Map<string, AiRun>()
    for (const r of runs) if (r.energy) last.set(`${r.model}|${r.runtime ?? r.backend}`, r)
    return [...last.values()].sort((a, b) => b.energy!.perWatt - a.energy!.perWatt)
  }, [runs])
  const tested = runs.some((r) => r.kind === 'speed')
  const without = ['CPU', 'GPU'].filter((part) => rows.some((r) => unread(r.energy!.missing).includes(part)))
  return (
    <Card title={t('ai.eff.title')} info={t('ai.eff.about')}>
      {rows.length === 0 ? (
        <p className="text-[13px] text-mute">{tested ? t('ai.eff.noReading') : t('ai.eff.none')}</p>
      ) : (
        <Table className="max-h-[300px]">
          <thead>
            <tr>
              <Th>{t('ai.calc.model')}</Th>
              <Th right>{t('ai.eff.watts')}</Th>
              <Th right>{t('ai.m.perWatt')}</Th>
              <Th right>{t('ai.eff.cost')}</Th>
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => {
              const e = r.energy!
              return (
                <Tr key={r.id}>
                  <Td className="w-full max-w-0">
                    <div className="truncate font-medium" data-tip={r.model}>
                      {r.model}
                    </div>
                    <div className="text-[12.5px] text-mute">{engineOf(t, r)}</div>
                  </Td>
                  <Td right data-tip={e.whole ? t('ai.eff.whole') : unread(e.missing).length ? t('energy.missing', { list: list(unread(e.missing)) }) : t('ai.eff.parts')}>
                    {bound(e.missing, '≥')}
                    {watts(e.watts)}
                  </Td>
                  <Td right className="font-semibold">
                    {bound(e.missing, '≤')}
                    {t('ai.eff.perWatt', { n: num(e.perWatt, e.perWatt < 10 ? 2 : 1) })}
                  </Td>
                  <Td right>{e.kwhMillion === null ? <span className="text-mute">{t('ai.eff.free')}</span> : cost(e.kwhMillion * price, bound(e.missing, '≥'))}</Td>
                </Tr>
              )
            })}
          </tbody>
        </Table>
      )}
      {without.length > 0 && <p className="mt-3 text-[13px] text-mute">{t('energy.missing', { list: list(without) })}</p>}
      <div className="mt-auto flex items-center justify-between gap-4 pt-4 text-[13px] text-mute">
        <span>{t('ai.eff.note', { price: money(price) })}</span>
        <Button size="sm" onClick={() => go('hw.energy')}>
          {t('ai.eff.tariff')}
        </Button>
      </div>
    </Card>
  )
}
