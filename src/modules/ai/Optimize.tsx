import { Check, RefreshCw, X } from 'lucide-react'
import { useEffect, useMemo, useState, type ReactNode } from 'react'
import { ask, Badge, Button, Card, cn, Fold, Folds, IconButton, Legend, LineChart, Note, Page, Resolve, Segmented, Select, SensorText, SettingRow, Stat, Table, Td, TempInput, Th, Toggle, Tr, type BadgeTone, type ChartSeries } from '@/components/ui'
import { useI18n, type PlainKey } from '@/i18n'
import { fail } from '@/lib/fail'
import { dateTime, list, mem, num, temp } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { go } from '@/lib/nav'
import { persisted, useStore } from '@/lib/store'
import { live, primaryGpu, useReading, val } from '@/lib/telemetry'
import type { AiGuard, AiMode, AiPorts } from '@/types/ai'
import type { Commands, EcoLevel } from '@/types/ipc'
import { ServerAlerts } from './Alerts'
import { closing } from './describe'
import { coreMap, isSpilled } from './hardware'
import { AiTerm, saveAi, useAiSettings } from './shared'
import { VramUsers } from './VramUsers'

export default function OptimizePage() {
  const { t } = useI18n()
  const server = useApi('ai.server', undefined, { every: 2000 })
  const mode = useApi('ai.mode', undefined, { every: 5000 })
  const settings = useAiSettings()
  const [busy, setBusy] = useState(false)
  const set: SetMode = async (args) => {
    setBusy(true)
    await api('ai.setMode', args).catch(fail)
    await mode.refresh()
    setBusy(false)
  }
  return (
    <Page title={t('ai.opt.title')} subtitle={t('ai.opt.subtitle')}>
      {/* The spill has a card of its own below. */}
      <ServerAlerts s={server.data && { hot: server.data.hot, spill: null }} />
      <Resolve q={mode}>
        {(m) => (
          <>
            <div className="grid gap-5 xl:grid-cols-2">
              <Dedicated m={m} set={set} busy={busy} />
              <Quiet m={m} set={set} busy={busy} />
            </div>
            <Folds>
              <Fold id="guard" title={t('ai.guard.title')} hint={settings && (settings.guard.on ? t('ai.guard.hintOn', { gpu: temp(settings.guard.gpu), cpu: temp(settings.guard.cpu) }) : t('ai.guard.hintOff'))}>
                <Guard />
              </Fold>
              <Fold id="spill" title={t('ai.spill.title')} hint={t('ai.spill.hint')}>
                <Spill />
              </Fold>
              <Fold id="threads" title={t('ai.threads.title')} hint={t('ai.threads.hint')}>
                <Threads quiet={m.mode === 'quiet'} />
              </Fold>
              <Fold id="ports" title={t('ai.ports.title')} hint={t('ai.ports.hint')}>
                <Ports />
              </Fold>
              <Fold id="ai-drivers" title={t('ai.drv.title')} hint={t('ai.drv.hint')}>
                <Drivers />
              </Fold>
            </Folds>
          </>
        )}
      </Resolve>
    </Page>
  )
}

// ---------------------------------------------------------------- modes

type SetMode = (args: Commands['ai.setMode']['args']) => Promise<void>

const prefs = persisted('aiMode', { power: true, reopen: true, close: [] as string[], curve: null as number | null, level: 'quiet' as EcoLevel })

interface ModeProps {
  m: AiMode
  set: SetMode
  busy: boolean
}

function Dedicated({ m, set, busy }: ModeProps) {
  const { t } = useI18n()
  const p = useStore(prefs)
  const on = m.mode === 'dedicated'
  const q = useApi('ai.vram', undefined, { every: 4000, enabled: !on })
  const users = q.data?.users.filter((u) => u.closable) ?? []
  const chosen = users.filter((u) => p.close.includes(u.exe))
  const curve = m.curves.some((c) => c.id === p.curve) ? p.curve : null
  const nothing = !p.power && curve === null && !chosen.length
  const start = async () => {
    const ok = !chosen.length || (await ask({ title: t('ai.hogs.closeTitle'), body: closing(t, chosen), confirm: t('ai.hogs.closeOk') }))
    if (ok) await set({ mode: 'dedicated', power: p.power, curve, close: chosen.map((u) => u.exe), reopen: p.reopen })
  }
  return (
    <Card
      title={t('ai.mode.dedicated')}
      info={t('ai.mode.dedicatedAbout')}
      action={<Switch label={t('ai.mode.dedicated')} on={on} busy={busy} disabled={nothing} tip={nothing ? t('ai.mode.nothing') : m.mode === 'quiet' ? t('ai.mode.other') : undefined} onChange={(v) => void (v ? start() : set({ mode: 'off' }))} />}
    >
      {on ? (
        <On m={m} />
      ) : (
        <>
          <SettingRow title={t('ai.mode.power')} hint={t('ai.mode.powerHint')}>
            <Toggle label={t('ai.mode.power')} checked={p.power} onChange={(power) => prefs.set((s) => ({ ...s, power }))} />
          </SettingRow>
          {m.curves.length > 0 && (
            <SettingRow title={t('ai.mode.fans')} hint={t('ai.mode.fansHint')}>
              <Select
                label={t('ai.mode.fans')}
                value={curve ?? 0}
                onChange={(id) => prefs.set((s) => ({ ...s, curve: id || null }))}
                options={[{ value: 0, label: t('ai.mode.sameFans') }, ...m.curves.map((c) => ({ value: c.id, label: c.name }))]}
              />
            </SettingRow>
          )}
          <div className="pt-3.5">
            <div className="font-medium">{t('ai.mode.close')}</div>
            {users.length ? (
              <VramUsers users={users} marked={p.close} disabled={busy} onChange={(close) => prefs.set((s) => ({ ...s, close }))} className="mt-1" />
            ) : (
              <p className="mt-0.5 text-[13px] text-mute">{t('ai.mode.closeNone')}</p>
            )}
            {chosen.length > 0 && (
              <label className="mt-3 flex items-center justify-between gap-6 text-[13px]">
                {t('ai.mode.reopen')}
                <Toggle label={t('ai.mode.reopen')} checked={p.reopen} onChange={(reopen) => prefs.set((s) => ({ ...s, reopen }))} />
              </label>
            )}
          </div>
        </>
      )}
    </Card>
  )
}

function Switch({ label, on, busy, disabled, tip, onChange }: { label: string; on: boolean; busy: boolean; disabled?: boolean; tip?: string | undefined; onChange: (on: boolean) => void }) {
  return (
    <span data-tip={on ? undefined : tip}>
      <Toggle label={label} checked={on} disabled={busy || (!on && disabled)} onChange={onChange} />
    </span>
  )
}

/** A mode that is on: since when and what it did. */
function On({ m, children }: { m: AiMode; children?: ReactNode }) {
  const { t } = useI18n()
  return (
    <div className="flex flex-col gap-3">
      <p className="text-[13px] text-mute">{t('ai.mode.on', { when: dateTime(m.since ?? 0) })}</p>
      {children}
      {m.closed.length > 0 && <p className="text-[13px] text-mute">{t('ai.mode.closed', { names: list(m.closed) })}</p>}
      {m.notes.map((n) => (
        <Note key={n} tone="warn">
          {n}
        </Note>
      ))}
    </div>
  )
}

const LEVELS: EcoLevel[] = ['light', 'quiet', 'minimum']

function Quiet({ m, set, busy }: ModeProps) {
  const { t } = useI18n()
  const { level } = useStore(prefs)
  const eco = useApi('eco.status')
  const hw = useApi('ai.hardware')
  const on = m.mode === 'quiet'
  const shown = on ? (eco.data?.level ?? level) : level
  const l = eco.data?.levels.find((x) => x.level === shown)
  const half = hw.data && Math.max(1, Math.floor(hw.data.cpu.best / 2))
  const numbers = (
    <div className="flex flex-wrap gap-x-8 gap-y-3">
      <Stat size="md" label={t('ai.mode.cpuUpTo')} value={l ? `${l.cpuPercent}%` : '—'} />
      <Stat size="md" label={t('ai.mode.gpuUpTo')} value={l ? `${l.gpuPercent}%` : '—'} />
      <Stat size="md" label={t('ai.mode.threads')} value={half ? num(half) : '—'} />
    </div>
  )
  return (
    <Card
      title={t('ai.mode.quiet')}
      info={t('ai.mode.quietAbout')}
      action={<Switch label={t('ai.mode.quiet')} on={on} busy={busy} tip={m.mode === 'dedicated' ? t('ai.mode.other') : undefined} onChange={(v) => void set(v ? { mode: 'quiet', level } : { mode: 'off' })} />}
    >
      {on ? (
        <On m={m}>
          {numbers}
          <p className="text-[13px] text-mute">{t('ai.mode.threadsNext')}</p>
        </On>
      ) : (
        <>
          <Segmented label={t('ai.mode.level')} value={level} onChange={(v) => prefs.set((s) => ({ ...s, level: v }))} options={LEVELS.map((v) => ({ value: v, label: t(`eco.${v}`), tip: t(`eco.${v}Hint`) }))} />
          <div className="mt-5">{numbers}</div>
          {!m.elevated && <p className="mt-3 text-[13px] text-mute">{t('ai.mode.cpuOnly')}</p>}
        </>
      )}
    </Card>
  )
}

// ---------------------------------------------------------------- threads

const USED = 'bg-ink'
const SECOND = 'bg-fill/35'
const SLOW = 'border border-fill/50'

function Threads({ quiet }: { quiet: boolean }) {
  const { t } = useI18n()
  const q = useApi('ai.hardware')
  const settings = useAiSettings()
  const own = settings?.server.threads ?? null
  return (
    <Card title={<AiTerm k="cores">{t('ai.threads.title')}</AiTerm>} info={t('ai.threads.about')}>
      <Resolve q={q}>
        {({ cpu }) => {
          const cores = coreMap(cpu)
          return (
            <>
              <div className="truncate text-[13px] text-mute">{cpu.name}</div>
              <ul className="mt-2.5 flex flex-wrap gap-1.5" aria-hidden>
                {cores.map((c, i) => (
                  <li key={i} className="flex h-7 gap-0.5 rounded-md border border-line p-[3px]" data-tip={c.fast ? undefined : t('ai.threads.slow')}>
                    {Array.from({ length: c.threads }, (_, n) => (
                      <span key={n} className={cn('w-2 rounded-[3px]', c.fast ? (n === 0 ? USED : SECOND) : SLOW)} />
                    ))}
                  </li>
                ))}
              </ul>
              <div className="mt-2.5 flex flex-wrap gap-x-5 gap-y-1 text-[12.5px] text-mute">
                <Key color={USED}>{t('ai.threads.used')}</Key>
                {cores.some((c) => c.threads > 1) && <Key color={SECOND}>{t('ai.threads.fast')}</Key>}
                {cpu.eCores > 0 && <Key color={SLOW}>{t('ai.threads.slow')}</Key>}
              </div>
              <div className="mt-4 flex flex-wrap gap-x-8 gap-y-3">
                <Stat size="md" label={t('ai.threads.write')} value={num(cpu.best)} hint="-t" />
                <Stat size="md" label={t('ai.threads.read')} value={num(cpu.batch)} hint="-tb" />
                <Stat size="md" label={t('ai.threads.sees')} value={num(cpu.threads)} />
              </div>
              <div className="mt-4 flex items-center justify-between gap-4 text-[13px] text-mute">
                <span>{own !== null && own !== cpu.best ? t('ai.threads.own', { count: own }) : quiet && own === null ? t('ai.threads.halved') : t('ai.threads.auto')}</span>
                {settings && own !== null && own !== cpu.best && (
                  <Button size="sm" onClick={() => void saveAi({ server: { ...settings.server, threads: null } })}>
                    {t('ai.threads.use', { n: cpu.best })}
                  </Button>
                )}
              </div>
            </>
          )
        }}
      </Resolve>
    </Card>
  )
}

function Key({ color, children }: { color: string; children: ReactNode }) {
  return (
    <span className="inline-flex items-center gap-2">
      <span className={cn('h-3.5 w-2 rounded-[3px]', color)} aria-hidden />
      {children}
    </span>
  )
}

// ---------------------------------------------------------------- spill

const TRAIL = 300
const GB = 1024 ** 3
const LENT = 256 * 1024 ** 2

interface Reading {
  t: number
  used: number | null
  shared: number | null
}

/** Readings of the last five minutes. They only exist while the screen is open. */
function useTrail(): Reading[] {
  const [trail, set] = useState<Reading[]>([])
  useEffect(
    () =>
      live.subscribe(() => {
        const s = live.get().snapshot
        const g = primaryGpu(s)
        if (s && g) set((l) => (l.at(-1)?.t === s.ts ? l : [...l, { t: s.ts, used: val(g.vramUsed), shared: val(g.vramShared) }].slice(-TRAIL)))
      }),
    [],
  )
  return trail
}

function Spill() {
  const { t } = useI18n()
  const g = useReading(primaryGpu)
  const [used, total, shared] = [val(g?.vramUsed), val(g?.vramTotal), val(g?.vramShared)]
  return (
    <Card title={<AiTerm k="spill">{t('ai.spill.title')}</AiTerm>} info={t('ai.spill.about')}>
      {!g || g.integrated ? (
        <p className="text-[13px] text-mute">{t('ai.layers.noCard')}</p>
      ) : g.asleep ? (
        <p className="text-[13px] text-mute">{t('ai.hogs.asleep')}</p>
      ) : (
        <>
          <SpillState used={used} total={total} shared={shared} />
          <SpillChart total={total} />
        </>
      )}
    </Card>
  )
}

function SpillState({ used, total, shared }: { used: number | null; total: number | null; shared: number | null }) {
  const { t } = useI18n()
  const spilled = isSpilled(used, total, shared)
  const q = useApi('ai.vram', undefined, { every: 4000, enabled: spilled })
  const who = q.data?.users.filter((u) => u.shared > LENT).sort((a, b) => b.shared - a.shared) ?? []
  if (spilled)
    return (
      <Note tone="warn">
        {t('ai.spill.now', { size: mem(shared!) })} {t('ai.spill.fix')}
        {who.length > 0 && <span className="mt-1 block text-mute">{t('ai.spill.who', { names: list(who.map((u) => `${u.title} (${mem(u.shared)})`)) })}</span>}
      </Note>
    )
  const near = used !== null && total !== null && used / total > 0.92
  return (
    <div className="flex items-baseline justify-between gap-4 text-[13px]">
      <span className={near ? 'text-warn' : 'text-mute'}>{shared === null ? t('ai.spill.unknown') : near ? t('ai.spill.near') : t('ai.spill.fine')}</span>
      {used !== null && total !== null && <span className="num shrink-0">{t('ai.hogs.used', { used: mem(used), total: mem(total) })}</span>}
    </div>
  )
}

function SpillChart({ total }: { total: number | null }) {
  const { t, lang } = useI18n()
  const trail = useTrail()
  const { times, series } = useMemo(() => {
    const gb = (v: number | null) => v && v / GB
    const series: ChartSeries[] = [
      { id: 'card', label: t('ai.spill.card'), values: trail.map((r) => gb(r.used)), area: true },
      { id: 'ram', label: t('ai.spill.ram'), values: trail.map((r) => gb(r.shared)), color: 'series-3' },
    ]
    return { times: trail.map((r) => r.t), series }
    // The names change with the language.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [trail, lang])
  const refs = useMemo(() => (total ? [{ value: total / GB, label: t('ai.spill.limit') }] : []), [total, t])
  return (
    <div className="mt-4">
      <Legend series={series} />
      <LineChart times={times} series={series} refs={refs} label={t('ai.spill.chart')} height={180} min={0} {...(total && { max: (total / GB) * 1.12 })} unit="GB" digits={1} windowMs={TRAIL * 1000} className="mt-2" />
    </div>
  )
}

// ---------------------------------------------------------------- heat

function Guard() {
  const { t } = useI18n()
  const settings = useAiSettings()
  if (!settings) return <Card title={t('ai.guard.title')} info={t('ai.guard.about')} />
  const g = settings.guard
  const set = (patch: Partial<AiGuard>) => void saveAi({ guard: { ...g, ...patch } })
  const limit = (key: 'gpu' | 'cpu') => (
    <SettingRow title={t(`ai.guard.${key}`)} hint={<Now part={key} />}>
      <TempInput label={t(`ai.guard.${key}`)} width="w-24" min={60} max={105} value={g[key]} disabled={!g.on} onCommit={(v) => set({ [key]: v })} />
    </SettingRow>
  )
  return (
    <Card title={t('ai.guard.title')} info={t('ai.guard.about')}>
      <SettingRow title={t('ai.guard.on')} hint={t('ai.guard.onHint')}>
        <Toggle label={t('ai.guard.on')} checked={g.on} onChange={(on) => set({ on })} />
      </SettingRow>
      {limit('gpu')}
      {limit('cpu')}
      <SettingRow title={t('ai.guard.stop')} hint={t('ai.guard.stopHint')}>
        <Toggle label={t('ai.guard.stop')} checked={g.stop} disabled={!g.on} onChange={(stop) => set({ stop })} />
      </SettingRow>
    </Card>
  )
}

function Now({ part }: { part: 'gpu' | 'cpu' }) {
  const { t } = useI18n()
  const value = useReading((s) => (part === 'cpu' ? s.cpu : primaryGpu(s))?.temp)
  const v = val(value)
  return v === null ? <SensorText value={value} format={temp} /> : <span className="num">{t('ai.guard.now', { value: temp(v) })}</span>
}

// ---------------------------------------------------------------- ports

const REACH: Record<AiPorts['rows'][number]['reach'], { label: PlainKey; tip: PlainKey; tone: BadgeTone }> = {
  local: { label: 'ai.ports.local', tip: 'ai.ports.localTip', tone: 'neutral' },
  blocked: { label: 'ai.ports.blocked', tip: 'ai.ports.blockedTip', tone: 'neutral' },
  network: { label: 'ai.ports.network', tip: 'ai.ports.networkTip', tone: 'warn' },
}

function Ports() {
  const { t } = useI18n()
  const q = useApi('ai.ports')
  const exposed = q.data?.rows.filter((r) => r.reach === 'network' && !r.ours).length ?? 0
  return (
    <Card
      title={t('ai.ports.title')}
      info={t('ai.ports.about')}
      action={
        <>
          {q.data && <Badge tone={exposed ? 'warn' : 'neutral'}>{exposed ? t('ai.ports.exposed', { count: exposed }) : t('ai.ports.safe')}</Badge>}
          <IconButton icon={RefreshCw} label={t('ai.common.again')} onClick={() => void q.refresh()} />
        </>
      }
    >
      <Resolve q={q}>
        {({ rows, checked }) => (
          <>
            {rows.length === 0 ? (
              <p className="text-[13px] text-mute">{t('ai.ports.none')}</p>
            ) : (
              <Table>
                <thead>
                  <tr>
                    <Th>{t('ai.ports.port')}</Th>
                    <Th>{t('ai.ports.program')}</Th>
                    <Th>{t('ai.ports.reach')}</Th>
                    <Th>{t('ai.ports.advice')}</Th>
                  </tr>
                </thead>
                <tbody>
                  {rows.map((r) => (
                    <Tr key={`${r.port}-${r.process}`}>
                      <Td className="num font-medium">{r.port}</Td>
                      <Td>
                        <span className="block">{r.program ?? r.process}</span>
                        {r.program && <span className="block text-[12.5px] text-mute">{r.process}</span>}
                      </Td>
                      <Td>
                        <Badge tone={r.ours ? 'neutral' : REACH[r.reach].tone} tip={t(REACH[r.reach].tip)}>
                          {t(REACH[r.reach].label)}
                        </Badge>
                      </Td>
                      <Td className="text-mute">{r.ours ? t('ai.ports.ours') : (r.advice ?? '—')}</Td>
                    </Tr>
                  ))}
                </tbody>
              </Table>
            )}
            <p className="num mt-3 text-[12.5px] text-mute">{t('ai.ports.checked', { ports: checked.join(', ') })}</p>
          </>
        )}
      </Resolve>
    </Card>
  )
}

// ---------------------------------------------------------------- driver

function Drivers() {
  const { t } = useI18n()
  const q = useApi('ai.accelerators')
  return (
    <Card
      title={t('ai.drv.title')}
      info={t('ai.drv.about')}
      action={
        <Button size="sm" onClick={() => go('tools.drivers')}>
          {t('ai.drv.open')}
        </Button>
      }
    >
      <Resolve q={q}>
        {({ drivers }) => (
          <ul className="flex flex-col gap-5">
            {drivers.map((d) => {
              const missing = d.needs.filter((n) => !n.ok)
              return (
                <li key={d.gpu}>
                  <div className="font-medium">{d.gpu}</div>
                  <div className="num text-[13px] text-mute">{d.version ? t('ai.drv.driver', { version: d.version }) : t('ai.drv.unknown')}</div>
                  <ul className="mt-2 flex flex-col gap-1.5 text-[13px]">
                    {d.needs.map((n) => (
                      <li key={n.name} className="flex items-center gap-2.5">
                        {n.ok ? <Check size={15} className="shrink-0 text-ok" aria-label={t('ai.common.yes')} /> : <X size={15} className="shrink-0 text-warn" aria-label={t('ai.common.no')} />}
                        <span>{n.name}</span>
                        <span className="num ml-auto text-mute">{t('ai.drv.from', { version: n.min })}</span>
                      </li>
                    ))}
                  </ul>
                  <p className={cn('mt-2 text-[13px]', missing.length ? 'text-warn' : 'text-mute')}>{missing.length ? t('ai.drv.old', { names: list(missing.map((n) => n.name)) }) : t('ai.drv.fine')}</p>
                  {d.newer && <p className="num mt-1 text-[13px] text-mute">{t('ai.drv.newer', { version: d.newer })}</p>}
                </li>
              )
            })}
          </ul>
        )}
      </Resolve>
    </Card>
  )
}
