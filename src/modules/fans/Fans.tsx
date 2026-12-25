import { Copy, Fan as FanIcon, LocateFixed, Plus, Power, ShieldCheck, Trash2, X } from 'lucide-react'
import { useCallback, useEffect, useRef, useState } from 'react'
import { ask, Badge, Button, Card, cn, Empty, IconButton, Note, NumberInput, Page, Resolve, Segmented, Select, SettingRow, Slider, TempInput, TextInput } from '@/components/ui'
import { useI18n } from '@/i18n'
import { openExternal, useApp } from '@/lib/app'
import { fail } from '@/lib/fail'
import { num, temp } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import { val } from '@/lib/telemetry'
import { toast } from '@/lib/toast'
import { degreesApart, tempUnit } from '@/lib/units'
import type { Fan, FanCurve, FansStatus } from '@/types/ipc'
import { addPoint, MAX_POINTS, movePoint, percentAt, removePoint, T_MAX, T_MIN } from './curve'
import { CurveEditor } from './CurveEditor'

type Draft = { curves: FanCurve[]; assign: Record<string, number> }

const NEW: Omit<FanCurve, 'name'> = {
  id: 0,
  sources: ['cpu', 'gpu'],
  mix: 'max',
  points: [
    [35, 25],
    [50, 35],
    [65, 55],
    [78, 80],
    [88, 100],
  ],
  hysteresis: 4,
}

const assignOf = (d: FansStatus): Draft['assign'] => Object.fromEntries(d.fans.flatMap((f) => (f.curve === null ? [] : [[f.id, f.curve]])))

/** Editing with automatic saving: the change shows up right away and goes to the disk shortly after. */
function useDraft(refresh: () => Promise<void>) {
  const [draft, setDraft] = useState<Draft | null>(null)
  const pending = useRef<Draft | null>(null)
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined)

  const flush = useCallback(async () => {
    clearTimeout(timer.current)
    const d = pending.current
    if (!d) return
    pending.current = null
    try {
      await api('fans.save', d)
    } catch (e) {
      fail(e)
    }
    await refresh()
    if (!pending.current) setDraft(null)
  }, [refresh])
  useEffect(
    () => () => {
      // Leaving the screen doesn't lose the last change.
      clearTimeout(timer.current)
      if (pending.current) void api('fans.save', pending.current).catch(fail)
      pending.current = null
    },
    [],
  )
  /** `later`: only shows it on the screen, so that dragging doesn't save on every frame. */
  const change = (d: Draft, later = false) => {
    setDraft(d)
    clearTimeout(timer.current)
    if (later) return
    pending.current = d
    timer.current = setTimeout(() => void flush(), 300)
  }
  return { draft, change, flush }
}

export default function FansPage() {
  const { t } = useI18n()
  const q = useApi('fans.status', undefined, { every: 1000 })
  return (
    <Page title={t('fans.title')} subtitle={t('fans.subtitle')} action={q.data && <MainSwitch d={q.data} refresh={q.refresh} />}>
      <Resolve q={q} loading={t('fans.loading')}>
        {(d) => <Body d={d} refresh={q.refresh} />}
      </Resolve>
    </Page>
  )
}

function MainSwitch({ d, refresh }: { d: FansStatus; refresh: () => Promise<void> }) {
  const { t } = useI18n()
  const [busy, setBusy] = useState(false)
  const set = async (on: boolean) => {
    setBusy(true)
    try {
      await api('fans.power', { on })
      if (!on) toast.ok(t('fans.released'))
    } catch (e) {
      fail(e)
    }
    await refresh()
    setBusy(false)
  }
  if (!d.fans.length && !d.on) return null
  return (
    <>
      {d.running && <Badge tone="ok">{t('fans.controlling')}</Badge>}
      {d.on ? (
        <Button icon={Power} busy={busy} onClick={() => void set(false)}>
          {t('fans.release')}
        </Button>
      ) : (
        <Button variant="primary" icon={Power} busy={busy} disabled={d.fans.every((f) => f.curve === null)} tip={t('fans.pickFirst')} onClick={() => void set(true)}>
          {t('fans.activate')}
        </Button>
      )}
    </>
  )
}

function Body({ d, refresh }: { d: FansStatus; refresh: () => Promise<void> }) {
  const { t, rich } = useI18n()
  const { draft, change, flush } = useDraft(refresh)
  const { curves, assign } = draft ?? { curves: d.curves, assign: assignOf(d) }
  const [sel, setSel] = useState(() => curves.find((c) => Object.values(assign).includes(c.id))?.id ?? curves[0]?.id ?? 0)
  const curve = curves.find((c) => c.id === sel) ?? curves[0]
  const names = new Set(curves.map((c) => c.name))
  const free = (base: string) => {
    for (let i = 1; ; i++) {
      const n = i === 1 ? base : `${base} ${i}`
      if (!names.has(n)) return n
    }
  }
  const create = async (c: FanCurve) => {
    await flush()
    try {
      const r = await api('fans.save', { curves: [...curves, c], assign })
      setSel(r.curves.at(-1)!.id)
    } catch (e) {
      fail(e)
    }
    await refresh()
  }
  const remove = async (c: FanCurve) => {
    const used = d.fans.filter((f) => assign[f.id] === c.id).length
    if (!(await ask({ title: t('fans.deleteTitle', { name: c.name }), body: used ? t('fans.deleteUsed') : t('fans.deleteUnused'), confirm: t('common.delete'), danger: true }))) return
    setSel(curves.find((x) => x.id !== c.id)?.id ?? 0)
    change({ curves: curves.filter((x) => x.id !== c.id), assign: Object.fromEntries(Object.entries(assign).filter(([, id]) => id !== c.id)) })
  }
  const asked = d.asked && curves.find((c) => c.id === d.asked?.curve)
  return (
    <>
      {asked && (
        <Note icon={ShieldCheck}>
          {rich(d.asked?.by === 'ai' ? 'fans.byAi' : 'fans.byProfile', { name: <span className="font-medium text-ink">{asked.name}</span> })}
        </Note>
      )}
      <div className="grid items-start gap-5 xl:grid-cols-[minmax(0,1fr)_400px]">
        <Card>
          <div className="mb-4 flex flex-wrap items-center gap-2">
            {curves.length > 0 && curve && <Segmented label={t('fans.curve')} value={curve.id} onChange={setSel} options={curves.map((c) => ({ value: c.id, label: c.name }))} />}
            <Button size="sm" variant="ghost" icon={Plus} onClick={() => void create({ ...NEW, name: free(t('fans.new')) })}>
              {t('fans.new')}
            </Button>
          </div>
          {curve ? (
            <Editor
              key={curve.id}
              c={curve}
              d={d}
              onChange={(c, later) => change({ curves: curves.map((x) => (x.id === c.id ? c : x)), assign }, later)}
              onCopy={() => void create({ ...curve, id: 0, name: free(t('fans.copyOf', { name: curve.name })) })}
              onRemove={() => void remove(curve)}
            />
          ) : (
            <Empty title={t('fans.none')}>{t('fans.noneHint')}</Empty>
          )}
        </Card>
        <div className="flex flex-col gap-5">
          <FanList d={d} curves={curves} assign={assign} onAssign={(a) => change({ curves, assign: a })} />
          <Card title={t('fans.protection')}>
            <ul className="flex flex-col gap-2.5 text-[13px] text-mute">
              <li>
                {t('fans.critical', { cpu: temp(d.critical.cpu), gpu: temp(d.critical.gpu) })}
              </li>
              <li>{t('fans.failsafe')}</li>
              <li>{t('fans.pump')}</li>
            </ul>
          </Card>
        </div>
      </div>
    </>
  )
}

function Editor({ c, d, onChange, onCopy, onRemove }: { c: FanCurve; d: FansStatus; onChange: (c: FanCurve, later?: boolean) => void; onCopy: () => void; onRemove: () => void }) {
  const { t } = useI18n()
  const [sel, setSel] = useState(0)
  const [name, setName] = useState(c.name)
  const i = Math.min(sel, c.points.length - 1)
  const [heat, p] = c.points[i]!
  const set = (patch: Partial<FanCurve>, later?: boolean) => onChange({ ...c, ...patch }, later)
  const rename = () => {
    const n = name.trim()
    if (n && n !== c.name) set({ name: n })
    else setName(c.name)
  }
  // Without the engine running, the marker shows what the curve would do at the current temperature.
  const temps = d.sources.filter((s) => c.sources.includes(s.id)).flatMap((s) => val(s.temp) ?? [])
  const now = temps.length ? (c.mix === 'max' ? Math.max(...temps) : temps.reduce((a, b) => a + b, 0) / temps.length) : null
  const live = d.live[c.id] ?? { temp: now, held: now, percent: null, critical: false, note: null }
  const held = live.held ?? live.temp
  return (
    <>
      <div className="mb-3 flex items-center gap-2">
        <TextInput className="w-60" aria-label={t('fans.name')} maxLength={40} value={name} onChange={(e) => setName(e.target.value)} onBlur={rename} onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.blur()} />
        <IconButton icon={Copy} label={t('fans.duplicate')} onClick={onCopy} />
        <IconButton icon={Trash2} label={t('fans.delete')} onClick={onRemove} />
        <p className="num ml-auto text-[13px] text-mute">
          {held === null ? t('fans.noTemp') : t('fans.now', { t: temp(held), n: num(live.percent ?? percentAt(c.points, held)) })}
        </p>
      </div>
      {live.critical && <Note tone="crit">{t('fans.criticalNow')}</Note>}
      {live.note && <Note tone="warn">{live.note}</Note>}
      <CurveEditor points={c.points} selected={i} onSelect={setSel} onChange={(points) => set({ points }, true)} onEnd={(points) => set({ points })} live={live} hysteresis={c.hysteresis} />
      <div className="mt-2 mb-5 flex flex-wrap items-center gap-2.5 text-[13px] text-mute">
        <span className="num">{t('fans.point', { n: i + 1 })}</span>
        <TempInput label={t('fans.pointTemp')} value={heat} min={T_MIN} max={T_MAX} width="w-24" onCommit={(v) => set({ points: movePoint(c.points, i, v, p) })} />
        <NumberInput label={t('fans.pointSpeed')} value={p} min={0} max={100} unit="%" width="w-24" onCommit={(v) => set({ points: movePoint(c.points, i, heat, v) })} />
        <Button
          size="sm"
          icon={Plus}
          disabled={c.points.length >= MAX_POINTS}
          tip={t('fans.addTip')}
          onClick={() => {
            const r = addPoint(c.points)
            if (!r) return
            setSel(r.index)
            set({ points: r.points })
          }}
        >
          {t('fans.addPoint')}
        </Button>
        <Button size="sm" icon={X} disabled={c.points.length <= 2} onClick={() => set({ points: removePoint(c.points, i) })}>
          {t('fans.removePoint')}
        </Button>
      </div>
      <SettingRow title={t('fans.source')} hint={c.sources.length > 1 ? t('fans.mixed') : t('fans.mixHint')}>
        <Sources c={c} d={d} onChange={(sources) => set({ sources })} />
      </SettingRow>
      {c.sources.length > 1 && (
        <SettingRow title={t('fans.combine')} hint={t('fans.combineHint')}>
          <Segmented
            label={t('fans.combineTemps')}
            value={c.mix}
            onChange={(mix: FanCurve['mix']) => set({ mix })}
            options={[
              { value: 'max', label: t('fans.highest') },
              { value: 'average', label: t('fans.average') },
            ]}
          />
        </SettingRow>
      )}
      <SettingRow title={t('fans.hysteresis')} hint={t('fans.hysteresisHint')}>
        <Slider className="w-40" label={t('fans.hysteresisLabel')} min={0} max={15} value={c.hysteresis} onChange={(hysteresis) => set({ hysteresis }, true)} onCommit={(hysteresis) => set({ hysteresis })} />
        <span className="num w-14 text-right text-[13px]">{`${num(degreesApart(c.hysteresis), 1, 0)} ${tempUnit()}`}</span>
      </SettingRow>
    </>
  )
}

function Sources({ c, d, onChange }: { c: FanCurve; d: FansStatus; onChange: (v: string[]) => void }) {
  const { t } = useI18n()
  const main = d.sources.filter((s) => s.id === 'cpu' || s.id === 'gpu')
  const others = d.sources.filter((s) => s.id !== 'cpu' && s.id !== 'gpu')
  // A sensor that disappeared stays in the list, so that it can be removed.
  const extra = c.sources.filter((id) => !main.some((m) => m.id === id)).map((id) => others.find((o) => o.id === id) ?? { id, name: t('fans.missing'), hw: id, temp: null })
  const flip = (id: string) => {
    const next = c.sources.includes(id) ? c.sources.filter((x) => x !== id) : [...c.sources, id]
    if (next.length) onChange(next)
    else toast.info(t('fans.needsOne'))
  }
  return (
    <div className="flex max-w-[460px] flex-wrap justify-end gap-2">
      {[...main, ...extra].map((s) => {
        const on = c.sources.includes(s.id)
        return (
          <button
            key={s.id}
            type="button"
            role="checkbox"
            aria-checked={on}
            data-tip={s.hw}
            onClick={() => flip(s.id)}
            className={cn('num flex h-8 items-center gap-2 rounded-lg border px-3 text-[13px]', on ? 'border-line-strong bg-pill text-ink' : 'border-line text-mute hover:text-ink')}
          >
            {s.name}
            <span className="text-mute">{val(s.temp) === null ? '—' : temp(val(s.temp)!)}</span>
          </button>
        )
      })}
      {others.length > extra.length && (
        <Select
          className="h-8 w-40"
          label={t('fans.otherLabel')}
          value=""
          onChange={(id) => id && flip(id)}
          options={[{ value: '', label: t('fans.other') }, ...others.filter((o) => !c.sources.includes(o.id)).map((o) => ({ value: o.id, label: `${o.name} (${o.hw})` }))]}
        />
      )}
    </div>
  )
}

function FanList({ d, curves, assign, onAssign }: { d: FansStatus; curves: FanCurve[]; assign: Draft['assign']; onAssign: (a: Draft['assign']) => void }) {
  const { t } = useI18n()
  const elevated = useApp()?.elevated ?? false
  const [probing, setProbing] = useState<string | null>(null)
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined)
  useEffect(() => () => clearTimeout(timer.current), [])
  const identify = async (f: Fan) => {
    try {
      await api('fans.identify', { id: f.id })
      setProbing(f.id)
      clearTimeout(timer.current)
      timer.current = setTimeout(() => setProbing(null), 6000)
    } catch (e) {
      fail(e)
    }
  }
  if (!d.fans.length) {
    const action = !elevated ? (
      <Button size="sm" onClick={() => void elevate()}>
        {t('common.restartAsAdmin')}
      </Button>
    ) : d.reason?.includes('PawnIO') ? (
      <Button size="sm" onClick={() => void openExternal('https://pawnio.eu')}>
        {t('fans.pawnio')}
      </Button>
    ) : null
    return (
      <Card title={t('usage.fans')}>
        <Empty icon={FanIcon} title={t('fans.noFans')} action={action}>
          {t('fans.canDraw', { why: d.reason ?? '' })}
        </Empty>
      </Card>
    )
  }
  const set = (f: Fan, id: number) => {
    const next = { ...assign }
    if (id) next[f.id] = id
    else delete next[f.id]
    onAssign(next)
  }
  return (
    <Card title={t('usage.fans')} subtitle={t('fans.pickEach')}>
      <ul>
        {d.fans.map((f) => (
          <li key={f.id} className="border-b border-line-soft py-3.5 first:pt-0 last:border-0 last:pb-0">
            <div className="flex items-start gap-3">
              <div className="min-w-0 flex-1">
                <div className="truncate font-medium" data-tip={f.name}>
                  {f.name}
                </div>
                <div className="truncate text-[12.5px] text-mute">{f.hw}</div>
              </div>
              <div className="num text-right">
                <div className="font-medium">{f.rpm === null ? '—' : `${num(f.rpm)} RPM`}</div>
                <div className="text-[12.5px] text-mute">{f.percent !== null && `${num(f.percent)}%`}</div>
              </div>
            </div>
            <div className="mt-2.5 flex items-center gap-2">
              <Select
                className="min-w-0 flex-1"
                label={t('fans.curveOf', { name: f.name })}
                value={assign[f.id] ?? 0}
                onChange={(id) => set(f, id)}
                options={[{ value: 0, label: t('fans.auto') }, ...curves.map((c) => ({ value: c.id, label: c.name }))]}
              />
              <IconButton icon={LocateFixed} label={probing === f.id ? t('fans.probing') : t('fans.identify')} disabled={probing !== null} onClick={() => void identify(f)} />
            </div>
            {f.control === 'boost' && assign[f.id] !== undefined && <p className="mt-2 text-[12.5px] text-mute">{t('fans.boost')}</p>}
            {f.error && <p className="mt-2 text-[12.5px] text-warn">{f.error}</p>}
          </li>
        ))}
      </ul>
    </Card>
  )
}

