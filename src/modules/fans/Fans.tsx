import { Copy, Fan as FanIcon, LocateFixed, Plus, Power, ShieldCheck, Trash2, X } from 'lucide-react'
import { useCallback, useEffect, useRef, useState } from 'react'
import { ask, Badge, Button, Card, cn, Empty, IconButton, Note, NumberInput, Page, Resolve, Segmented, Select, SettingRow, Slider, TextInput } from '@/components/ui'
import { openExternal, useApp } from '@/lib/app'
import { fail } from '@/lib/fail'
import { num, temp } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import { val } from '@/lib/telemetry'
import { toast } from '@/lib/toast'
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

/** Edição com gravação automática: a mudança aparece na hora e vai para o disco logo depois. */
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
      // Sair da tela não perde a última mudança.
      clearTimeout(timer.current)
      if (pending.current) void api('fans.save', pending.current).catch(fail)
      pending.current = null
    },
    [],
  )
  /** `later`: só mostra na tela, para o arraste não gravar a cada quadro. */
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
  const q = useApi('fans.status', undefined, { every: 1000 })
  return (
    <Page title="Curvas de ventoinha" subtitle="A rotação acompanha a temperatura do jeito que você desenhar" action={q.data && <MainSwitch d={q.data} refresh={q.refresh} />}>
      <Resolve q={q} loading="Procurando as ventoinhas">
        {(d) => <Body d={d} refresh={q.refresh} />}
      </Resolve>
    </Page>
  )
}

function MainSwitch({ d, refresh }: { d: FansStatus; refresh: () => Promise<void> }) {
  const [busy, setBusy] = useState(false)
  const set = async (on: boolean) => {
    setBusy(true)
    try {
      await api('fans.power', { on })
      if (!on) toast.ok('As ventoinhas voltaram ao controle automático.')
    } catch (e) {
      fail(e)
    }
    await refresh()
    setBusy(false)
  }
  if (!d.fans.length && !d.on) return null
  return (
    <>
      {d.running && <Badge tone="ok">Controlando</Badge>}
      {d.on ? (
        <Button icon={Power} busy={busy} onClick={() => void set(false)}>
          Devolver ao automático
        </Button>
      ) : (
        <Button variant="primary" icon={Power} busy={busy} disabled={d.fans.every((f) => f.curve === null)} tip="Escolha antes uma curva para pelo menos uma ventoinha." onClick={() => void set(true)}>
          Ativar as curvas
        </Button>
      )}
    </>
  )
}

function Body({ d, refresh }: { d: FansStatus; refresh: () => Promise<void> }) {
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
    if (!(await ask({ title: `Apagar a curva ${c.name}?`, body: used ? 'As ventoinhas que usam esta curva voltam ao controle automático.' : 'Os pontos desenhados são perdidos.', confirm: 'Apagar', danger: true }))) return
    setSel(curves.find((x) => x.id !== c.id)?.id ?? 0)
    change({ curves: curves.filter((x) => x.id !== c.id), assign: Object.fromEntries(Object.entries(assign).filter(([, id]) => id !== c.id)) })
  }
  const game = d.game !== null && curves.find((c) => c.id === d.game)
  return (
    <>
      {game && (
        <Note icon={ShieldCheck}>
          O perfil do jogo aberto está usando a curva <span className="font-medium text-ink">{game.name}</span> em todas as ventoinhas.
        </Note>
      )}
      <div className="grid items-start gap-5 xl:grid-cols-[minmax(0,1fr)_400px]">
        <Card>
          <div className="mb-4 flex flex-wrap items-center gap-2">
            {curves.length > 0 && curve && <Segmented label="Curva" value={curve.id} onChange={setSel} options={curves.map((c) => ({ value: c.id, label: c.name }))} />}
            <Button size="sm" variant="ghost" icon={Plus} onClick={() => void create({ ...NEW, name: free('Nova curva') })}>
              Nova curva
            </Button>
          </div>
          {curve ? (
            <Editor
              key={curve.id}
              c={curve}
              d={d}
              onChange={(c, later) => change({ curves: curves.map((x) => (x.id === c.id ? c : x)), assign }, later)}
              onCopy={() => void create({ ...curve, id: 0, name: free(`${curve.name} (cópia)`) })}
              onRemove={() => void remove(curve)}
            />
          ) : (
            <Empty title="Nenhuma curva">Crie uma curva para começar.</Empty>
          )}
        </Card>
        <div className="flex flex-col gap-5">
          <FanList d={d} curves={curves} assign={assign} onAssign={(a) => change({ curves, assign: a })} />
          <Card title="Proteção">
            <ul className="flex flex-col gap-2.5 text-[13px] text-mute">
              <li>
                Com a CPU em {num(d.critical.cpu)} °C ou a GPU em {num(d.critical.gpu)} °C, as ventoinhas vão a 100%, seja qual for a curva.
              </li>
              <li>Se o alkaline fechar, travar ou perder a leitura de temperatura, o controle volta ao automático.</li>
              <li>Bombas de water cooler devem ficar sempre em 100%. Deixe no automático o conector em que a bomba estiver.</li>
            </ul>
          </Card>
        </div>
      </div>
    </>
  )
}

function Editor({ c, d, onChange, onCopy, onRemove }: { c: FanCurve; d: FansStatus; onChange: (c: FanCurve, later?: boolean) => void; onCopy: () => void; onRemove: () => void }) {
  const [sel, setSel] = useState(0)
  const [name, setName] = useState(c.name)
  const i = Math.min(sel, c.points.length - 1)
  const [t, p] = c.points[i]!
  const set = (patch: Partial<FanCurve>, later?: boolean) => onChange({ ...c, ...patch }, later)
  const rename = () => {
    const n = name.trim()
    if (n && n !== c.name) set({ name: n })
    else setName(c.name)
  }
  // Sem o motor ligado, o marcador mostra o que a curva faria com a temperatura de agora.
  const temps = d.sources.filter((s) => c.sources.includes(s.id)).flatMap((s) => val(s.temp) ?? [])
  const now = temps.length ? (c.mix === 'max' ? Math.max(...temps) : temps.reduce((a, b) => a + b, 0) / temps.length) : null
  const live = d.live[c.id] ?? { temp: now, held: now, percent: null, critical: false, note: null }
  const held = live.held ?? live.temp
  return (
    <>
      <div className="mb-3 flex items-center gap-2">
        <TextInput className="w-60" aria-label="Nome da curva" maxLength={40} value={name} onChange={(e) => setName(e.target.value)} onBlur={rename} onKeyDown={(e) => e.key === 'Enter' && e.currentTarget.blur()} />
        <IconButton icon={Copy} label="Duplicar a curva" onClick={onCopy} />
        <IconButton icon={Trash2} label="Apagar a curva" onClick={onRemove} />
        <p className="num ml-auto text-[13px] text-mute">
          {held === null ? 'Sem leitura de temperatura agora' : `Agora: ${temp(held)}, pede ${num(live.percent ?? percentAt(c.points, held))}%`}
        </p>
      </div>
      {live.critical && <Note tone="crit">Temperatura crítica: as ventoinhas estão em 100% até esfriar.</Note>}
      {live.note && <Note tone="warn">{live.note}</Note>}
      <CurveEditor points={c.points} selected={i} onSelect={setSel} onChange={(points) => set({ points }, true)} onEnd={(points) => set({ points })} live={live} hysteresis={c.hysteresis} />
      <div className="mt-2 mb-5 flex flex-wrap items-center gap-2.5 text-[13px] text-mute">
        <span className="num">Ponto {i + 1}</span>
        <NumberInput label="Temperatura do ponto" value={t} min={T_MIN} max={T_MAX} unit="°C" width="w-24" onCommit={(v) => set({ points: movePoint(c.points, i, v, p) })} />
        <NumberInput label="Rotação do ponto" value={p} min={0} max={100} unit="%" width="w-24" onCommit={(v) => set({ points: movePoint(c.points, i, t, v) })} />
        <Button
          size="sm"
          icon={Plus}
          disabled={c.points.length >= MAX_POINTS}
          tip="Também dá para acrescentar com dois cliques no gráfico."
          onClick={() => {
            const r = addPoint(c.points)
            if (!r) return
            setSel(r.index)
            set({ points: r.points })
          }}
        >
          Ponto
        </Button>
        <Button size="sm" icon={X} disabled={c.points.length <= 2} onClick={() => set({ points: removePoint(c.points, i) })}>
          Remover
        </Button>
      </div>
      <SettingRow title="Temperatura usada" hint={c.sources.length > 1 ? 'Curva mista: várias peças comandam a mesma ventoinha.' : 'Escolha mais de uma para criar uma curva mista.'}>
        <Sources c={c} d={d} onChange={(sources) => set({ sources })} />
      </SettingRow>
      {c.sources.length > 1 && (
        <SettingRow title="Como juntar" hint="A maior é a mais segura: a peça mais quente decide.">
          <Segmented
            label="Como juntar as temperaturas"
            value={c.mix}
            onChange={(mix: FanCurve['mix']) => set({ mix })}
            options={[
              { value: 'max', label: 'A maior' },
              { value: 'average', label: 'A média' },
            ]}
          />
        </SettingRow>
      )}
      <SettingRow title="Histerese" hint="Quantos graus a temperatura precisa cair para a ventoinha desacelerar. Evita o sobe e desce de rotação.">
        <Slider className="w-40" label="Histerese em graus" min={0} max={15} value={c.hysteresis} onChange={(hysteresis) => set({ hysteresis }, true)} onCommit={(hysteresis) => set({ hysteresis })} />
        <span className="num w-12 text-right text-[13px]">{temp(c.hysteresis)}</span>
      </SettingRow>
    </>
  )
}

function Sources({ c, d, onChange }: { c: FanCurve; d: FansStatus; onChange: (v: string[]) => void }) {
  const main = d.sources.filter((s) => s.id === 'cpu' || s.id === 'gpu')
  const others = d.sources.filter((s) => s.id !== 'cpu' && s.id !== 'gpu')
  // Um sensor que sumiu continua na lista, para a pessoa poder tirá-lo.
  const extra = c.sources.filter((id) => !main.some((m) => m.id === id)).map((id) => others.find((o) => o.id === id) ?? { id, name: 'Sensor ausente', hw: id, temp: null })
  const flip = (id: string) => {
    const next = c.sources.includes(id) ? c.sources.filter((x) => x !== id) : [...c.sources, id]
    if (next.length) onChange(next)
    else toast.info('A curva precisa de pelo menos uma temperatura.')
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
          label="Usar outro sensor"
          value=""
          onChange={(id) => id && flip(id)}
          options={[{ value: '', label: 'Outro sensor' }, ...others.filter((o) => !c.sources.includes(o.id)).map((o) => ({ value: o.id, label: `${o.name} (${o.hw})` }))]}
        />
      )}
    </div>
  )
}

function FanList({ d, curves, assign, onAssign }: { d: FansStatus; curves: FanCurve[]; assign: Draft['assign']; onAssign: (a: Draft['assign']) => void }) {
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
        Reiniciar como Admin
      </Button>
    ) : d.reason?.includes('PawnIO') ? (
      <Button size="sm" onClick={() => void openExternal('https://pawnio.eu')}>
        Site do PawnIO
      </Button>
    ) : null
    return (
      <Card title="Ventoinhas">
        <Empty icon={FanIcon} title="Nenhuma ventoinha controlável" action={action}>
          {d.reason} Você já pode desenhar as curvas: elas ficam salvas.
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
    <Card title="Ventoinhas" subtitle="Escolha a curva de cada uma">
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
                label={`Curva de ${f.name}`}
                value={assign[f.id] ?? 0}
                onChange={(id) => set(f, id)}
                options={[{ value: 0, label: 'Automático' }, ...curves.map((c) => ({ value: c.id, label: c.name }))]}
              />
              <IconButton icon={LocateFixed} label={probing === f.id ? 'Em 100% por alguns segundos' : 'Identificar: acelera esta ventoinha por 6 segundos'} disabled={probing !== null} onClick={() => void identify(f)} />
            </div>
            {f.control === 'boost' && assign[f.id] !== undefined && <p className="mt-2 text-[12.5px] text-mute">Nesta máquina a curva soma ao controle do fabricante: 0% é o automático.</p>}
            {f.error && <p className="mt-2 text-[12.5px] text-warn">{f.error}</p>}
          </li>
        ))}
      </ul>
    </Card>
  )
}

