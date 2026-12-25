import { Check, Copy, Download, ExternalLink, FolderOpen, MessagesSquare, Minus, Play, RefreshCw, RotateCw, Square, Trash2, Undo2 } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { ask, Badge, Button, Card, cn, Fold, Folds, IconButton, KV, Meter, Note, NumberInput, Page, Resolve, Segmented, Select, SettingRow, Toggle } from '@/components/ui'
import { useI18n } from '@/i18n'
import { openExternal } from '@/lib/app'
import { copy } from '@/lib/copy'
import { fail } from '@/lib/fail'
import { list, mem, num, size } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { useJob } from '@/lib/job'
import { go } from '@/lib/nav'
import { persisted, useStore } from '@/lib/store'
import { useReading } from '@/lib/telemetry'
import { toast } from '@/lib/toast'
import { useVisible } from '@/lib/window'
import { Progress } from '@/modules/components/ComponentsList'
import type { AcceleratorId, AiEndpoint, AiEnv, AiLaunch, AiOptions, AiProgram, AiServer, AiVram } from '@/types/ai'
import type { AiBackend } from '@/types/ipc'
import { ServerAlerts } from './Alerts'
import { closing } from './describe'
import { kilo, tokens } from './format'
import { AiTerm, BACKENDS, cacheName, Field, ModelSelect, saveAi, useAiSettings } from './shared'
import { VramUsers } from './VramUsers'

export default function EnginesPage() {
  const { t } = useI18n()
  return (
    <Page title={t('ai.eng.title')} subtitle={t('ai.eng.subtitle')}>
      <Programs />
      <Server />
      <Folds>
        <Fold id="builds" title={t('ai.builds.title')} hint={t('ai.builds.hint')}>
          <Builds />
        </Fold>
        <Fold id="hogs" title={t('ai.hogs.title')} hint={t('ai.hogs.hint')}>
          <Hogs />
        </Fold>
        <Fold id="accelerators" title={t('ai.accel.title')} hint={t('ai.accel.hint')}>
          <Accelerators />
        </Fold>
        <Fold id="variables" title={t('ai.env.title')} hint={t('ai.env.hint')}>
          <Variables />
        </Fold>
      </Folds>
    </Page>
  )
}

const PHASES = {
  off: { label: 'ai.server.off', tone: 'neutral' },
  loading: { label: 'ai.server.loading', tone: 'neutral' },
  ready: { label: 'ai.server.ready', tone: 'ok' },
  failed: { label: 'ai.server.failed', tone: 'crit' },
} as const

export function PhaseBadge({ phase }: { phase: AiServer['phase'] }) {
  const { t } = useI18n()
  return <Badge tone={PHASES[phase].tone}>{t(PHASES[phase].label)}</Badge>
}

const CONTEXTS = [2048, 4096, 8192, 16384, 32768, 65536, 131072]

/** The person who opened the other settings of the server probably wants them there next time. */
const prefs = persisted('ai-server', { more: false })

function Server() {
  const { t } = useI18n()
  const settings = useAiSettings()
  const q = useApi('ai.server', undefined, { every: 1000 })
  const [busy, setBusy] = useState(false)
  const [log, setLog] = useState(false)
  const { more } = useStore(prefs)
  const s = q.data
  if (!settings || !s) return <Card title={t('ai.server.title')}>{q.error ? <Note tone="crit">{q.error.message}</Note> : null}</Card>
  const o = settings.server
  const set = (patch: Partial<AiOptions>) => void saveAi({ server: { ...o, ...patch } })
  const run = async (cmd: 'ai.serverStart' | 'ai.serverStop' | 'ai.serverKeep') => {
    setBusy(true)
    await api(cmd).catch(fail)
    await q.refresh()
    setBusy(false)
  }
  const on = s.phase === 'loading' || s.phase === 'ready'
  const url = `http://127.0.0.1:${s.launch?.port ?? o.port}/v1`
  return (
    <Card
      title={t('ai.server.title')}
      info={t('ai.server.about')}
      action={
        <>
          {s.phase !== 'off' && <PhaseBadge phase={s.phase} />}
          {on ? (
            <>
              {s.stale && (
                <Button icon={RotateCw} busy={busy} onClick={() => void run('ai.serverStart')} tip={t('ai.server.restartTip')}>
                  {t('ai.server.restart')}
                </Button>
              )}
              <Button icon={Square} busy={busy} onClick={() => void run('ai.serverStop')}>
                {t('ai.server.stop')}
              </Button>
            </>
          ) : (
            <Button variant="primary" icon={Play} busy={busy} disabled={!o.model} onClick={() => void run('ai.serverStart')}>
              {t('ai.server.start')}
            </Button>
          )}
        </>
      }
    >
      <ModelSelect label={t('ai.calc.model')} value={o.model} onChange={(model) => set({ model, gpuLayers: null, cpuMoe: null })} />
      {more && (
      <div className="mt-5 grid gap-x-8 gap-y-4 md:grid-cols-2 xl:grid-cols-3">
        <Field label={<AiTerm k="context" />}>
          <Select label={t('ai.term.context.name')} className="w-full" value={o.context} onChange={(context) => set({ context })} options={[...new Set([...CONTEXTS, o.context])].sort((a, b) => a - b).map((v) => ({ value: v, label: kilo(v) }))} />
        </Field>
        <Field label={t('ai.server.backend')}>
          <Select
            label={t('ai.server.backend')}
            className="w-full"
            value={o.backend ?? ''}
            onChange={(v) => set({ backend: (v || null) as AiBackend | null })}
            options={[{ value: '', label: t('ai.server.best') }, ...(Object.keys(BACKENDS) as AiBackend[]).map((b) => ({ value: b, label: BACKENDS[b] }))]}
          />
        </Field>
        <Field label={<AiTerm k="offload">{t('ai.server.layers')}</AiTerm>}>
          <Auto label={t('ai.server.layers')} value={o.gpuLayers} start={s.launch?.gpuLayers ?? 0} max={999} onChange={(gpuLayers) => set({ gpuLayers })} />
        </Field>
        <Field label={<AiTerm k="cores">{t('ai.server.threads')}</AiTerm>}>
          <Auto label={t('ai.server.threads')} value={o.threads} start={s.launch?.threads ?? 4} min={1} max={256} onChange={(threads) => set({ threads })} />
        </Field>
        <Field label={<AiTerm k="moe">{t('ai.server.moe')}</AiTerm>}>
          <Auto label={t('ai.server.moe')} value={o.cpuMoe} start={s.launch?.cpuMoe ?? 0} max={999} onChange={(cpuMoe) => set({ cpuMoe })} />
        </Field>
        <Field label={<AiTerm k="kv" />}>
          <Segmented
            label={t('ai.term.kv.name')}
            value={o.cache}
            onChange={(cache) => set({ cache })}
            options={(['f16', 'q8', 'q4'] as const).map((v) => ({ value: v, label: cacheName(v), disabled: v !== 'f16' && !o.flash }))}
          />
        </Field>
        <Field label={<AiTerm k="flash" />}>
          <Toggle label={t('ai.term.flash.name')} checked={o.flash} onChange={(flash) => set({ flash, ...(!flash && { cache: 'f16' }) })} />
        </Field>
        <Field label={t('common.port')}>
          <NumberInput label={t('ai.server.port')} width="w-24" min={1024} max={65535} value={o.port} onCommit={(port) => set({ port })} />
        </Field>
      </div>
      )}
      <div className="mt-3 flex min-h-8 flex-wrap items-center gap-x-6 gap-y-2 text-[13px] text-mute">
        <button type="button" className="hover:text-ink" aria-expanded={more} onClick={() => prefs.set({ more: !more })}>
          {more ? t('ai.common.lessOptions') : t('ai.common.options')}
        </button>
        {on && (
          <span className="flex min-w-0 items-center gap-1">
            <span className="num selectable truncate">{url}</span>
            <IconButton icon={Copy} label={t('ai.server.copyUrl')} onClick={() => void copy(url, t('ai.common.copied'))} />
          </span>
        )}
        <span className="ml-auto flex gap-2">
          {s.phase === 'ready' && (
            <Button size="sm" icon={MessagesSquare} onClick={() => go('ai.playground')}>
              {t('ai.server.chat')}
            </Button>
          )}
          {s.phase !== 'off' && (
            <Button size="sm" variant="ghost" aria-expanded={log} onClick={() => setLog(!log)}>
              {log ? t('ai.server.hideLog') : t('ai.server.log')}
            </Button>
          )}
        </span>
      </div>
      {on && s.guest && (
        <div className="mt-4">
          <Note
            action={
              <Button size="sm" busy={busy} onClick={() => void run('ai.serverKeep')}>
                {t('ai.server.keep')}
              </Button>
            }
          >
            {t('ai.server.guest')}
          </Note>
        </div>
      )}
      {s.phase === 'failed' && s.error && (
        <div className="mt-4">
          <Note tone="crit">{s.error}</Note>
        </div>
      )}
      {(s.hot || s.spill) && (
        <div className="mt-4">
          <ServerAlerts s={s} />
        </div>
      )}
      {!o.model && s.phase === 'off' && <p className="mt-3 text-[13px] text-mute">{t('ai.server.noModel')}</p>}
      {s.phase === 'ready' && s.launch && <Opened s={s} l={s.launch} />}
      {log && s.phase !== 'off' && <Log key={s.since} live={on} />}
    </Card>
  )
}

/** A number that alkaline chooses, unless the person does. */
function Auto({ label, value, start, min = 0, max, onChange }: { label: string; value: number | null; start: number; min?: number; max: number; onChange: (v: number | null) => void }) {
  const { t } = useI18n()
  return (
    <div className="flex items-center gap-2">
      <Segmented
        label={label}
        value={value === null ? 'auto' : 'own'}
        onChange={(v) => onChange(v === 'auto' ? null : Math.max(min, start))}
        options={[
          { value: 'auto', label: t('ai.common.auto') },
          { value: 'own', label: t('ai.common.manual') },
        ]}
      />
      {value !== null && <NumberInput label={label} width="w-20" min={min} max={max} value={value} onCommit={onChange} />}
    </div>
  )
}

function Opened({ s, l }: { s: AiServer; l: AiLaunch }) {
  const { t } = useI18n()
  return (
    <div className="mt-4 rounded-lg bg-track px-4 py-3">
      <KV
        cols={3}
        rows={[
          [t('ai.calc.model'), l.name],
          [t('ai.server.backend'), `${l.label} · ${l.tag}`],
          [t('ai.server.layers'), l.gpuLayers === 0 ? t('ai.server.onCpu') : t('ai.layers.of', { n: Math.min(l.gpuLayers, l.layers), total: l.layers })],
          [t('ai.server.threads'), t('ai.server.threadsOf', { n: l.threads, batch: l.batchThreads })],
          [t('ai.server.opened'), s.loadSeconds === null ? null : t('ai.load.seconds', { n: num(s.loadSeconds, 1) })],
          s.live.vram !== null ? [t('ai.common.vram'), mem(s.live.vram)] : [t('ai.common.ram'), s.live.ram === null ? null : mem(s.live.ram)],
        ]}
      />
    </div>
  )
}

const MAX_LINES = 400

function Log({ live }: { live: boolean }) {
  const { t } = useI18n()
  const [lines, setLines] = useState<string[]>([])
  const box = useRef<HTMLOListElement>(null)
  const next = useRef(0)
  const visible = useVisible()
  useEffect(() => {
    if (!visible) return
    let alive = true
    let timer: ReturnType<typeof setTimeout> | undefined
    const tick = async () => {
      const r = await api('ai.serverLog', { after: next.current }).catch(() => null)
      if (!alive) return
      if (r?.lines.length) {
        next.current = r.next
        setLines((l) => [...l, ...r.lines].slice(-MAX_LINES))
      }
      if (live) timer = setTimeout(() => void tick(), 700)
    }
    void tick()
    return () => {
      alive = false
      clearTimeout(timer)
    }
  }, [live, visible])
  useEffect(() => {
    const el = box.current
    if (el) el.scrollTop = el.scrollHeight
  }, [lines])
  return (
    <div className="relative mt-4 rounded-lg border border-line bg-track p-3 pr-12">
      <div className="absolute top-1.5 right-1.5">
        <IconButton icon={Copy} label={t('ai.common.copy')} onClick={() => void copy(lines.join('\n'), t('ai.common.copied'))} />
      </div>
      <ol ref={box} className="flex h-56 flex-col gap-0.5 overflow-y-auto font-mono text-[12px] leading-5 break-all text-mute select-text">
        {lines.map((l, i) => (
          <li key={i}>{l}</li>
        ))}
      </ol>
    </div>
  )
}

/** Installs the engine and tells which build is the fastest on this PC. */
function Builds() {
  const { t } = useI18n()
  const job = useJob('components.status', 'components.install', 'components.stop', 500)
  const runs = useApi('ai.runs')
  const settings = useAiSettings()
  const nvidia = useReading((s) => s.gpus.some((g) => g.vendor === 'nvidia')) ?? false
  const [asked, setAsked] = useState<AiBackend | null>(null)
  const engine = job.data?.items.find((i) => i.id === 'llama')
  const task = job.data?.tasks.find((x) => x.id === 'llama')
  const builds = engine?.builds ?? []
  const best = engine?.backend
  // One CUDA is enough: the one that the driver of this PC accepts.
  const shown = (['cuda13', 'cuda12', 'vulkan', 'cpu'] as const).filter((b) => builds.some((x) => x.backend === b) || b === best || !b.startsWith('cuda') || (nvidia && !best?.startsWith('cuda') && b === 'cuda13'))
  // Speeds only compare with the same model and the same number of layers in both.
  const speeds = (runs.data ?? []).filter((r) => r.kind === 'speed' && r.speed.tg128 !== null && r.backend)
  const model = speeds.findLast((r) => new Set(speeds.filter((x) => x.model === r.model).map((x) => x.backend)).size > 1)?.model ?? speeds.at(-1)?.model
  const speed = (b: AiBackend) => {
    const all = speeds.filter((r) => r.backend === b && r.model === model).map((r) => r.speed.tg128!)
    return all.length ? Math.max(...all) : null
  }
  const measured = shown.filter((b) => speed(b) !== null)
  const fastest = measured.length > 1 ? measured.reduce((a, b) => (speed(b)! > speed(a)! ? b : a)) : null

  const remove = async (backend: AiBackend, tag: string, bytes: number) => {
    const ok = await ask({ title: t('comp.removeTitle'), body: t('comp.removeBody', { name: `llama.cpp ${tag} · ${BACKENDS[backend]}`, size: size(bytes) }), confirm: t('comp.removeOk') })
    if (!ok) return
    await api('components.remove', { tag, backend }).catch(fail)
    await job.refresh()
  }
  return (
    <Card title={t('ai.builds.title')} info={t('ai.builds.about')}>
      <ul className="flex flex-col divide-y divide-line-soft">
        {shown.map((b) => {
          const build = builds.find((x) => x.backend === b)
          const v = speed(b)
          const working = job.running && task && asked === b
          return (
            <li key={b} className="py-3 first:pt-0 last:pb-0">
              <div className="flex items-center gap-3">
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="font-medium">{BACKENDS[b]}</span>
                    {build && <span className="num text-[13px] text-mute">{build.tag}</span>}
                    {b === best && <Badge>{t('ai.builds.best')}</Badge>}
                    {b === fastest && <Badge>{t('ai.builds.fastest')}</Badge>}
                  </div>
                  <p className="mt-0.5 text-[13px] text-mute">{t(`ai.builds.${b}`)}</p>
                </div>
                {v !== null && (
                  <span className="num shrink-0 text-[13px]" data-tip={model}>
                    {tokens(v)}
                  </span>
                )}
                {build ? (
                  <>
                    <IconButton icon={Trash2} label={t('comp.remove')} disabled={job.running} onClick={() => void remove(b, build.tag, build.bytes)} />
                    <Button size="sm" disabled={settings?.server.backend === b} onClick={() => settings && void saveAi({ server: { ...settings.server, backend: b } })}>
                      {settings?.server.backend === b ? t('ai.builds.inUse') : t('ai.builds.use')}
                    </Button>
                  </>
                ) : (
                  <Button
                    size="sm"
                    icon={Download}
                    busy={working || false}
                    disabled={job.running || job.busy}
                    {...(b === best && engine ? { tip: t('ai.builds.size', { size: size(engine.bytes, 0) }) } : {})}
                    onClick={() => {
                      setAsked(b)
                      void job.start({ ids: ['llama'], backend: b })
                    }}
                  >
                    {t('comp.install')}
                  </Button>
                )}
              </div>
              {working && task.step !== 'queued' && task.step !== 'done' && task.step !== 'failed' && <Progress task={task} />}
              {!job.running && asked === b && task?.step === 'failed' && (
                <div className="mt-2">
                  <Note tone="crit">{task.error}</Note>
                </div>
              )}
            </li>
          )
        })}
      </ul>
      <div className="mt-4 flex items-center justify-between gap-4 border-t border-line-soft pt-3 text-[13px] text-mute">
        <span className="min-w-0">{model ? t('ai.builds.measured', { model }) : t('ai.builds.notMeasured')}</span>
        <Button size="sm" onClick={() => go('ai.bench')}>
          {t('ai.builds.compare')}
        </Button>
      </div>
    </Card>
  )
}

const ACCELERATORS: Record<AcceleratorId, string> = { cuda: 'CUDA', vulkan: 'Vulkan', rocm: 'ROCm / HIP', directml: 'DirectML', opencl: 'OpenCL', npu: 'NPU' }

function Accelerators() {
  const { t } = useI18n()
  const q = useApi('ai.accelerators')
  return (
    <Card title={t('ai.accel.title')} info={t('ai.accel.about')} action={<IconButton icon={RefreshCw} label={t('ai.common.again')} onClick={() => void q.refresh()} />}>
      <Resolve q={q}>
        {(a) => (
          <>
            <ul className="flex flex-col">
              {a.items.map((i) => (
                <li key={i.id} className="flex items-start gap-3 border-b border-line-soft py-2 text-[13px]" >
                  {i.present ? <Check size={15} strokeWidth={2.2} className="mt-0.5 shrink-0 text-ok-2" aria-label={t('ai.common.yes')} /> : <Minus size={15} className="mt-0.5 shrink-0 text-faint" aria-label={t('ai.common.no')} />}
                  <span className="min-w-0 flex-1">
                    <span className={cn('font-medium', !i.present && 'text-mute')}>{ACCELERATORS[i.id]}</span>
                    <span className="block text-mute">{t(`ai.accel.${i.id}`)}</span>
                  </span>
                  <span className="num max-w-[45%] shrink-0 text-right text-mute">{i.asleep ? t('ai.multi.asleep') : i.present ? [i.version, i.detail].filter(Boolean).join(' · ') : t('ai.accel.absent')}</span>
                </li>
              ))}
            </ul>
            <div className="mt-3 text-[13px] text-mute">{t('ai.accel.cpu')}</div>
            <div className="mt-2 flex flex-wrap gap-1.5">
              {a.cpu.map((f) => (
                <Badge key={f}>{f}</Badge>
              ))}
              {a.missing.map((f) => (
                <Badge key={f} tip={t('ai.accel.missing')}>
                  <span className="line-through decoration-faint">{f}</span>
                </Badge>
              ))}
            </div>
          </>
        )}
      </Resolve>
    </Card>
  )
}

/** The programs that hold the memory of the card at this moment. */
function Hogs() {
  const { t } = useI18n()
  const q = useApi('ai.vram', undefined, { every: 3000 })
  return (
    <Card title={t('ai.hogs.title')} info={t('ai.hogs.about')}>
      <Resolve q={q}>{(v) => <HogList v={v} refresh={q.refresh} />}</Resolve>
    </Card>
  )
}

function HogList({ v, refresh }: { v: AiVram; refresh: () => Promise<void> }) {
  const { t } = useI18n()
  const [marked, setMarked] = useState<string[]>([])
  const [busy, setBusy] = useState(false)
  if (!v.total) return <p className="text-[13px] text-mute">{t('ai.layers.noCard')}</p>
  if (v.asleep) return <p className="text-[13px] text-mute">{t('ai.hogs.asleep')}</p>
  const chosen = v.users.filter((u) => u.closable && marked.includes(u.exe))
  const freed = chosen.reduce((s, u) => s + u.dedicated, 0)
  const close = async () => {
    const ok = await ask({ title: t('ai.hogs.closeTitle'), body: closing(t, chosen), confirm: t('ai.hogs.closeOk') })
    if (!ok) return
    setBusy(true)
    try {
      const r = await api('ai.closeVram', { names: chosen.map((u) => u.exe) })
      if (r.kept.length) toast.info(t('ai.hogs.kept', { names: list(r.kept) }))
      else toast.ok(t('ai.hogs.closed', { size: mem(freed) }))
      setMarked([])
    } catch (e) {
      fail(e)
    }
    await refresh()
    setBusy(false)
  }
  return (
    <>
      <div className="mb-3 flex items-baseline justify-between gap-4 text-[13px]">
        <span className="truncate text-mute">{v.gpu}</span>
        <span className="num">{v.used === null ? mem(v.total) : t('ai.hogs.used', { used: mem(v.used), total: mem(v.total) })}</span>
      </div>
      <Meter label={t('ai.common.vram')} value={v.used} max={v.total} />
      {v.users.length === 0 ? (
        <p className="mt-4 text-[13px] text-mute">{t('ai.hogs.none')}</p>
      ) : (
        <VramUsers users={v.users} marked={marked} disabled={busy} onChange={setMarked} className="mt-3 grid gap-x-10 lg:grid-cols-2" />
      )}
      <div className="mt-4 flex justify-end">
        <Button disabled={!chosen.length} busy={busy} onClick={() => void close()}>
          {chosen.length ? t('ai.hogs.close', { size: mem(freed) }) : t('ai.hogs.choose')}
        </Button>
      </div>
    </>
  )
}

function Programs() {
  const { t } = useI18n()
  const q = useApi('ai.programs', undefined, { every: 15_000 })
  const servers = useApi('ai.endpoints', undefined, { every: 4000 })
  const [others, setOthers] = useState(false)
  const of = (p: AiProgram) => (servers.data ?? []).filter((e) => (e.program ? e.program === p.id : p.ports.some((x) => x.port === e.port)))
  return (
    <Card title={t('ai.apps.title')}>
      <Resolve q={q} loading={t('ai.apps.looking')}>
        {(all) => {
          const rows = all.map((p) => ({ p, on: of(p) }))
          const here = rows.filter(({ p, on }) => p.installed || p.running || on.length > 0).sort((a, b) => Number(b.p.running) - Number(a.p.running))
          const rest = rows.filter((r) => !here.includes(r))
          return (
            <>
              {here.length === 0 && <p className="text-[13.5px] text-mute">{t('ai.apps.none')}</p>}
              <ul>
                {here.map(({ p, on }) => (
                  <ProgramRow key={p.id} p={p} on={on} refresh={servers.refresh} />
                ))}
              </ul>
              {rest.length > 0 && (
                <button type="button" className="mt-3 self-start text-[13px] text-mute hover:text-ink" aria-expanded={others} onClick={() => setOthers(!others)}>
                  {others ? t('ai.apps.fewer') : t('ai.apps.more', { n: rest.length })}
                </button>
              )}
              {others && (
                <ul className="mt-2 grid gap-x-10 lg:grid-cols-2">
                  {rest.map(({ p }) => (
                    <li key={p.id} className="flex h-11 items-center gap-3 border-b border-line-soft text-[13px]">
                      <span className="shrink-0">{p.name}</span>
                      <span className="min-w-0 flex-1 truncate text-mute">{t(`ai.apps.${p.id}`)}</span>
                      <IconButton icon={ExternalLink} label={t('ai.apps.page')} onClick={() => void openExternal(p.page)} />
                    </li>
                  ))}
                </ul>
              )}
            </>
          )
        }}
      </Resolve>
    </Card>
  )
}

/** One program: what it's doing now, or what it's for. */
function ProgramRow({ p, on, refresh }: { p: AiProgram; on: AiEndpoint[]; refresh: () => Promise<void> }) {
  const { t } = useI18n()
  const [busy, setBusy] = useState(false)
  const open = p.running || on.length > 0
  const loaded = on.flatMap((e) => e.loaded)
  const queue = on.find((e) => e.queue)?.queue
  const doing = loaded.length ? list(loaded.map((l) => [l.name, l.size && mem(l.size)].filter(Boolean).join(' · '))) : queue && queue[0] + queue[1] > 0 ? t('ai.apps.queue', { now: queue[0], next: queue[1] }) : t('ai.apps.idle')
  const ports = [...new Set([...p.ports.map((x) => x.port), ...on.map((e) => e.port)])]
  const exposed = p.ports.some((x) => x.open)
  const free = async () => {
    setBusy(true)
    try {
      for (const e of on.filter((x) => x.frees)) await api('ai.freeMemory', { port: e.port })
      toast.ok(t('ai.apps.freed', { name: p.name }))
    } catch (e) {
      fail(e)
    }
    await refresh()
    setBusy(false)
  }
  return (
    <li className="flex h-14 items-center gap-4 border-b border-line-soft last:border-0">
      <div className="min-w-0 flex-1">
        <div className="flex items-baseline gap-2">
          <span className="truncate font-medium">{p.name}</span>
          <span className="num shrink-0 text-[12.5px] text-faint">{p.version ?? on.find((e) => e.version)?.version}</span>
        </div>
        <div className="num truncate text-[13px] text-mute">{open ? doing : t(`ai.apps.${p.id}`)}</div>
      </div>
      {on.some((e) => e.frees) && (
        <Button size="sm" busy={busy} onClick={() => void free()} tip={t('ai.apps.freeTip')}>
          {t('ai.apps.free')}
        </Button>
      )}
      <span className="num w-40 shrink-0 truncate text-right text-[13px]">
        {open ? t('ai.apps.running') : <span className="text-mute">{t('ai.apps.closed')}</span>}
        {ports.length > 0 && (
          <span className={exposed ? 'text-warn' : 'text-mute'} data-tip={exposed ? t('ai.apps.open') : t('ai.apps.local')} tabIndex={0}>
            {` · ${ports.map((x) => `:${x}`).join(' ')}`}
          </span>
        )}
      </span>
      {p.path ? (
        <IconButton icon={FolderOpen} label={t('ai.common.reveal')} onClick={() => void api('app.reveal', { target: p.path! }).catch(fail)} />
      ) : (
        <IconButton icon={ExternalLink} label={t('ai.apps.page')} onClick={() => void openExternal(p.page)} />
      )}
    </li>
  )
}

function Variables() {
  const { t } = useI18n()
  const q = useApi('ai.env')
  return (
    <Card title={t('ai.env.title')} info={t('ai.env.about')}>
      <Resolve q={q}>
        {(e) => (
          <>
            {e.running && e.vars.some((v) => v.changed) && (
              <div className="mb-3">
                <Note>{t('ai.env.restart')}</Note>
              </div>
            )}
            {e.vars.map((v) => (
              <Variable key={v.name} v={v} refresh={q.refresh} />
            ))}
          </>
        )}
      </Resolve>
    </Card>
  )
}

function Variable({ v, refresh }: { v: AiEnv['vars'][number]; refresh: () => Promise<void> }) {
  const { t } = useI18n()
  const [busy, setBusy] = useState(false)
  const set = async (value: string | null) => {
    setBusy(true)
    await api('ai.setEnv', { name: v.name, value }).catch(fail)
    await refresh()
    setBusy(false)
  }
  const folder = async () => {
    try {
      const chosen = await api('app.pickFolder')
      if (chosen) await set(chosen)
    } catch (e) {
      fail(e)
    }
  }
  const now = v.value ?? v.machine
  return (
    <SettingRow
      title={<span className="font-mono text-[12.5px]">{v.name}</span>}
      hint={
        <>
          {v.about}
          {v.kind === 'folder' && <span className="mt-0.5 block truncate font-mono text-[12px]">{now ?? v.default}</span>}
        </>
      }
    >
      {v.changed && <IconButton icon={Undo2} label={t('ai.env.undo')} disabled={busy} onClick={() => void set(null)} />}
      {v.kind === 'folder' ? (
        <Button size="sm" icon={FolderOpen} busy={busy} onClick={() => void folder()}>
          {t('ai.env.choose')}
        </Button>
      ) : (
        <Select
          label={v.name}
          disabled={busy}
          value={now ?? ''}
          onChange={(x) => x && void set(x)}
          options={[...(now === null ? [{ value: '', label: t('ai.env.default', { value: v.default }) }] : []), ...[...new Set([...v.options, ...(now === null ? [] : [now])])].map((x) => ({ value: x, label: x }))]}
        />
      )}
    </SettingRow>
  )
}
