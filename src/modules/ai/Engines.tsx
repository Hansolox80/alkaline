import { Check, Copy, Download, ExternalLink, FolderOpen, MessagesSquare, Minus, Play, RefreshCw, RotateCw, Square, Trash2, Trophy, Undo2 } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { ask, Badge, Button, Card, Checkbox, cn, IconButton, KV, Meter, Note, NumberInput, Page, Resolve, Segmented, Select, SettingRow, Toggle } from '@/components/ui'
import { useI18n } from '@/i18n'
import { openExternal } from '@/lib/app'
import { copy } from '@/lib/copy'
import { fail } from '@/lib/fail'
import { list, mem, num, size } from '@/lib/format'
import { api, useApi, useVisible } from '@/lib/ipc'
import { useJob } from '@/lib/job'
import { go } from '@/lib/nav'
import { useSnapshot } from '@/lib/telemetry'
import { toast } from '@/lib/toast'
import { Progress } from '@/modules/components/ComponentsList'
import type { AcceleratorId, AiEnv, AiLaunch, AiOptions, AiProgram, AiServer, AiVram } from '@/types/ai'
import type { AiBackend } from '@/types/ipc'
import { AiTerm, BACKENDS, cacheName, Field, kilo, ModelSelect, saveAi, tokens, useAiSettings } from './shared'

export default function EnginesPage() {
  const { t } = useI18n()
  return (
    <Page title={t('ai.eng.title')} subtitle={t('ai.eng.subtitle')}>
      <Server />
      <div className="grid items-start gap-5 xl:grid-cols-2">
        <Builds />
        <Accelerators />
      </div>
      <Hogs />
      <div className="grid items-start gap-5 xl:grid-cols-2">
        <Programs />
        <Variables />
      </div>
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

/** Something chosen on the screen isn't what the server opened with. */
export function outdated(o: AiOptions, l: AiLaunch): boolean {
  const differs = (chosen: number | string | null, used: number | string) => chosen !== null && chosen !== used
  return (
    differs(o.model, l.model) ||
    o.port !== l.port ||
    o.context !== l.context ||
    o.flash !== l.flash ||
    o.cache !== l.cache ||
    differs(o.gpuLayers, l.gpuLayers) ||
    differs(o.cpuMoe, l.cpuMoe) ||
    differs(o.threads, l.threads) ||
    differs(o.backend, l.backend)
  )
}

const CONTEXTS = [2048, 4096, 8192, 16384, 32768, 65536, 131072]

function Server() {
  const { t } = useI18n()
  const settings = useAiSettings()
  const q = useApi('ai.server', undefined, { every: 1000 })
  const [busy, setBusy] = useState(false)
  const [log, setLog] = useState(false)
  const s = q.data
  if (!settings || !s) return <Card title={t('ai.server.title')}>{q.error ? <Note tone="crit">{q.error.message}</Note> : null}</Card>
  const o = settings.server
  const set = (patch: Partial<AiOptions>) => void saveAi({ server: { ...o, ...patch } })
  const run = async (cmd: 'ai.serverStart' | 'ai.serverStop') => {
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
      subtitle={t('ai.server.about')}
      action={
        <>
          <PhaseBadge phase={s.phase} />
          {on ? (
            <>
              {s.launch && outdated(o, s.launch) && (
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
      <div className="grid gap-x-8 gap-y-4 md:grid-cols-2 xl:grid-cols-4">
        <Field label={t('ai.calc.model')} className="md:col-span-2">
          <ModelSelect label={t('ai.calc.model')} value={o.model} onChange={(model) => set({ model, gpuLayers: null, cpuMoe: null })} />
        </Field>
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
      </div>
      <div className="mt-4 flex flex-wrap items-center gap-x-8 gap-y-3 border-t border-line-soft pt-4 text-[13px]">
        <label className="flex items-center gap-3">
          <AiTerm k="flash" />
          <Toggle label={t('ai.term.flash.name')} checked={o.flash} onChange={(flash) => set({ flash, ...(!flash && { cache: 'f16' }) })} />
        </label>
        <span className="flex items-center gap-3">
          <span className="text-mute">{t('common.port')}</span>
          <NumberInput label={t('ai.server.port')} width="w-24" min={1024} max={65535} value={o.port} onCommit={(port) => set({ port })} />
        </span>
        <span className="flex min-w-0 items-center gap-1 text-mute">
          <span className="num selectable truncate">{url}</span>
          <IconButton icon={Copy} label={t('ai.server.copyUrl')} onClick={() => void copy(url, t('ai.common.copied'))} />
        </span>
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
      {s.phase === 'failed' && s.error && (
        <div className="mt-4">
          <Note tone="crit">{s.error}</Note>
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
  const nvidia = useSnapshot()?.gpus.some((g) => g.vendor === 'nvidia') ?? false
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
    <Card title={t('ai.builds.title')} subtitle={t('ai.builds.about')}>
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
                    {b === fastest && (
                      <Badge tone="ok" icon={Trophy}>
                        {t('ai.builds.fastest')}
                      </Badge>
                    )}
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
    <Card title={t('ai.accel.title')} subtitle={t('ai.accel.about')} action={<IconButton icon={RefreshCw} label={t('ai.common.again')} onClick={() => void q.refresh()} />}>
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
                <Badge key={f} tone="ok">
                  {f}
                </Badge>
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
    <Card title={t('ai.hogs.title')} subtitle={t('ai.hogs.about')}>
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
    const ok = await ask({ title: t('ai.hogs.closeTitle'), body: t('ai.hogs.closeBody', { names: list(chosen.map((u) => u.title)) }), confirm: t('ai.hogs.closeOk') })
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
        <ul className="mt-3 grid gap-x-10 lg:grid-cols-2">
          {v.users.map((u) => (
            <li key={u.exe} className="flex items-center gap-3 border-b border-line-soft py-2 text-[13px]">
              <Checkbox label={u.title} checked={marked.includes(u.exe)} disabled={!u.closable || busy} onChange={(on) => setMarked((m) => (on ? [...m, u.exe] : m.filter((x) => x !== u.exe)))} />
              <span className="min-w-0 flex-1 truncate" data-tip={u.closable ? undefined : t('ai.hogs.locked')}>
                {u.title}
                {u.title !== u.exe && <span className="ml-2 text-mute">{u.exe}</span>}
              </span>
              <span className="num shrink-0">{mem(u.dedicated)}</span>
            </li>
          ))}
        </ul>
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
  const q = useApi('ai.programs')
  const state = (p: AiProgram) => (p.running ? t('ai.apps.running') : p.installed ? t('ai.apps.installed') : t('ai.apps.absent'))
  return (
    <Card title={t('ai.apps.title')} subtitle={t('ai.apps.about')} action={<IconButton icon={RefreshCw} label={t('ai.common.again')} onClick={() => void q.refresh()} />}>
      <Resolve q={q}>
        {(all) => (
          <ul className="flex flex-col">
            {[...all]
              .sort((a, b) => Number(b.installed) + Number(b.running) - Number(a.installed) - Number(a.running))
              .map((p) => (
                <li key={p.id} className="flex items-center gap-3 border-b border-line-soft py-2 last:border-0">
                  <span className="min-w-0 flex-1">
                    <span className="flex items-baseline gap-2">
                      <span className={cn('truncate font-medium', !p.installed && !p.running && 'text-mute')}>{p.name}</span>
                      {p.version && <span className="num truncate text-[12.5px] text-mute">{p.version}</span>}
                    </span>
                    <span className="block truncate text-[12.5px] text-mute">{t(`ai.apps.${p.id}`)}</span>
                  </span>
                  {p.ports.map((x) => (
                    <Badge key={x.port} tone={x.open ? 'warn' : 'neutral'} tip={x.open ? t('ai.apps.open') : t('ai.apps.local')}>
                      {`:${x.port}`}
                    </Badge>
                  ))}
                  <Badge tone={p.running ? 'ok' : 'neutral'}>{state(p)}</Badge>
                  {p.path ? (
                    <IconButton icon={FolderOpen} label={t('ai.common.reveal')} onClick={() => void api('app.reveal', { target: p.path! }).catch(fail)} />
                  ) : (
                    <IconButton icon={ExternalLink} label={t('ai.apps.page')} onClick={() => void openExternal(p.page)} />
                  )}
                </li>
              ))}
          </ul>
        )}
      </Resolve>
    </Card>
  )
}

function Variables() {
  const { t } = useI18n()
  const q = useApi('ai.env')
  return (
    <Card title={t('ai.env.title')} subtitle={t('ai.env.about')}>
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
