import { Gamepad2, RotateCcw, Vibrate } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { Badge, Button, Card, Empty, Meter, Page, Segmented, Stat, cn, type BadgeTone } from '@/components/ui'
import { num, pct } from '@/lib/format'
import { useVisible } from '@/lib/ipc'
import { toast } from '@/lib/toast'
import { circularity, coverage, driftLevel, emptyOutline, trace, type DriftLevel, type Outline } from './stick'

interface Pad {
  index: number
  id: string
  standard: boolean
  axes: number[]
  buttons: { pressed: boolean; value: number }[]
  rumble: boolean
}

/** Lê os controles a cada quadro, só enquanto a tela está visível. */
function usePads(): Pad[] {
  const [pads, setPads] = useState<Pad[]>([])
  const visible = useVisible()
  useEffect(() => {
    if (!visible) return
    let raf = 0
    let stamp = ''
    const tick = () => {
      raf = requestAnimationFrame(tick)
      const list = navigator.getGamepads().filter((g): g is Gamepad => g !== null && g.connected)
      const now = list.map((g) => `${g.index}:${g.timestamp}`).join()
      if (now === stamp) return
      stamp = now
      setPads(
        list.map((g) => ({
          index: g.index,
          // "Xbox 360 Controller (XInput STANDARD GAMEPAD)" → "Xbox 360 Controller"
          id: g.id.replace(/\s*\((?:.*GAMEPAD|.*Vendor:.*)\)\s*$/i, '') || 'Controle',
          standard: g.mapping === 'standard',
          axes: [...g.axes],
          buttons: g.buttons.map((b) => ({ pressed: b.pressed, value: b.value })),
          rumble: Boolean(g.vibrationActuator),
        })),
      )
    }
    raf = requestAnimationFrame(tick)
    return () => cancelAnimationFrame(raf)
  }, [visible])
  return pads
}

const NAMES = ['A', 'B', 'X', 'Y', 'LB', 'RB', 'LT', 'RT', 'Voltar', 'Iniciar', 'Analógico E', 'Analógico D', '↑', '↓', '←', '→', 'Guia']

export default function GamepadPage() {
  const pads = usePads()
  const [chosen, setChosen] = useState(0)
  const pad = pads.find((p) => p.index === chosen) ?? pads[0]
  return (
    <Page
      title="Controle"
      subtitle="Desvio dos analógicos, círculo completo, gatilhos, botões e vibração"
      action={pads.length > 1 && <Segmented label="Controle" value={pad?.index ?? 0} onChange={setChosen} options={pads.map((p) => ({ value: p.index, label: `${p.index + 1}. ${p.id.slice(0, 22)}` }))} />}
    >
      {pad ? (
        <View key={`${pad.index}${pad.id}`} pad={pad} />
      ) : (
        <Card>
          <Empty icon={Gamepad2} title="Nenhum controle detectado">
            Conecte o controle e aperte qualquer botão. O Windows só libera a leitura depois do primeiro toque.
          </Empty>
        </Card>
      )}
    </Page>
  )
}

function View({ pad }: { pad: Pad }) {
  const [round, setRound] = useState(0)
  const sticks = pad.axes.length >= 4 ? 2 : pad.axes.length >= 2 ? 1 : 0
  return (
    <>
      <Card
        title={pad.id}
        subtitle={pad.standard ? 'Mapeamento padrão reconhecido' : 'Mapeamento próprio: os nomes dos botões podem não bater'}
        action={
          <Button size="sm" icon={RotateCcw} onClick={() => setRound((r) => r + 1)}>
            Zerar
          </Button>
        }
      >
        <div className="grid grid-cols-[repeat(auto-fill,minmax(92px,1fr))] gap-2">
          {pad.buttons.map((b, i) => (
            <div
              key={i}
              className={cn(
                'num truncate rounded-lg border px-2 py-2 text-center text-[13px] transition-colors duration-75',
                b.pressed ? 'border-transparent bg-ink text-canvas' : 'border-line bg-track/60 text-mute',
              )}
            >
              {pad.standard ? (NAMES[i] ?? `Botão ${i + 1}`) : `Botão ${i + 1}`}
            </div>
          ))}
        </div>
      </Card>
      <div className="grid gap-5 lg:grid-cols-2">
        {Array.from({ length: sticks }, (_, i) => (
          <Stick key={`${i}/${round}`} title={i === 0 ? 'Analógico esquerdo' : 'Analógico direito'} x={pad.axes[i * 2]!} y={pad.axes[i * 2 + 1]!} />
        ))}
      </div>
      <div className="grid gap-5 lg:grid-cols-2">
        {pad.standard && pad.buttons.length > 7 && <Triggers key={round} left={pad.buttons[6]!.value} right={pad.buttons[7]!.value} />}
        <Rumble pad={pad} />
      </div>
    </>
  )
}

const DRIFT: Record<DriftLevel, { label: string; tone: BadgeTone }> = {
  none: { label: 'Sem desvio', tone: 'ok' },
  light: { label: 'Desvio leve', tone: 'warn' },
  bad: { label: 'Com drift', tone: 'crit' },
}

const REST_MS = 3000

function Stick({ title, x, y }: { title: string; x: number; y: number }) {
  const [outline, setOutline] = useState<Outline>(emptyOutline)
  const [measuring, setMeasuring] = useState(false)
  const [drift, setDrift] = useState<number | null>(null)
  const last = useRef({ x, y })
  last.current = { x, y }

  useEffect(() => setOutline((o) => trace(o, x, y)), [x, y])

  // Mede por 3 s com o analógico solto e fica com o maior afastamento do centro.
  useEffect(() => {
    if (!measuring) return
    let max = 0
    const start = performance.now()
    const t = setInterval(() => {
      max = Math.max(max, Math.hypot(last.current.x, last.current.y))
      if (performance.now() - start < REST_MS) return
      setDrift(max)
      setMeasuring(false)
    }, 16)
    return () => clearInterval(t)
  }, [measuring])

  const err = circularity(outline)
  const size = 220
  const c = size / 2
  // Folga para controles que passam do círculo.
  const k = (c - 8) / 1.3
  const shape = outline
    .map((r, i) => {
      const a = ((i + 0.5) / outline.length) * 2 * Math.PI
      return `${c + Math.cos(a) * r * k},${c + Math.sin(a) * r * k}`
    })
    .join(' ')
  return (
    <Card title={title} action={drift !== null && <Badge tone={DRIFT[driftLevel(drift)].tone}>{DRIFT[driftLevel(drift)].label}</Badge>}>
      <div className="flex flex-wrap items-center gap-8">
        <svg width={size} height={size} role="img" aria-label={`${title}: X ${num(x, 2)}, Y ${num(y, 2)}`} className="shrink-0">
          <circle cx={c} cy={c} r={k} fill="var(--track)" stroke="var(--line-strong)" />
          <line x1={c - k} x2={c + k} y1={c} y2={c} stroke="var(--line)" />
          <line y1={c - k} y2={c + k} x1={c} x2={c} stroke="var(--line)" />
          <polygon points={shape} fill="var(--fill)" fillOpacity="0.14" stroke="var(--fill)" strokeWidth="1.5" />
          <circle cx={c + x * k} cy={c + y * k} r="6" fill="var(--ink)" />
        </svg>
        <div className="flex min-w-0 flex-1 flex-col gap-4">
          <div className="grid grid-cols-2 gap-4">
            <Stat label="Horizontal" value={num(x, 3)} />
            <Stat label="Vertical" value={num(y, 3)} />
            <Stat label="Desvio em repouso" value={drift === null ? '—' : pct(drift * 100, 1)} hint={drift === null ? 'ainda não medido' : 'do curso total'} />
            <Stat label="Erro de círculo" value={err === null ? '—' : pct(err, 1)} hint={err === null ? `volta ${pct(coverage(outline) * 100)} completa` : err > 15 ? 'curso quadrado' : 'até 15% é comum'} />
          </div>
          <div>
            <Button size="sm" busy={measuring} onClick={() => setMeasuring(true)}>
              {measuring ? 'Solte o analógico' : 'Medir desvio'}
            </Button>
          </div>
        </div>
      </div>
      <p className="mt-3 text-[13px] text-mute">Gire o analógico encostado na borda para desenhar o contorno. Para medir o desvio, solte e espere 3 segundos.</p>
    </Card>
  )
}

function Triggers({ left, right }: { left: number; right: number }) {
  const [max, setMax] = useState([0, 0])
  useEffect(() => setMax((m) => (left > m[0]! || right > m[1]! ? [Math.max(m[0]!, left), Math.max(m[1]!, right)] : m)), [left, right])
  return (
    <Card title="Gatilhos" subtitle="Aperte até o fim: devem chegar a 100% e voltar a 0%">
      <div className="flex flex-col gap-4">
        {([['Esquerdo (LT)', left, max[0]!], ['Direito (RT)', right, max[1]!]] as const).map(([label, v, m]) => (
          <div key={label}>
            <div className="mb-1.5 flex justify-between text-[13px]">
              <span className="text-mute">{label}</span>
              <span className="num">
                {pct(v * 100)} <span className="text-mute">· maior {pct(m * 100)}</span>
              </span>
            </div>
            <Meter value={v * 100} label={label} />
          </div>
        ))}
      </div>
    </Card>
  )
}

function Rumble({ pad }: { pad: Pad }) {
  const play = async (strong: number, weak: number) => {
    const act = navigator.getGamepads()[pad.index]?.vibrationActuator
    try {
      const r = await act?.playEffect('dual-rumble', { duration: 700, strongMagnitude: strong, weakMagnitude: weak })
      if (r !== 'complete' && r !== 'preempted') toast.info('O controle não aceitou o comando de vibração.')
    } catch {
      toast.info('Este controle não aceita vibração por este modo de conexão.')
    }
  }
  return (
    <Card title="Vibração" subtitle="Cada motor deve vibrar de um lado">
      {pad.rumble ? (
        <div className="flex flex-wrap gap-2">
          <Button icon={Vibrate} onClick={() => void play(1, 0)}>
            Motor forte
          </Button>
          <Button icon={Vibrate} onClick={() => void play(0, 1)}>
            Motor fraco
          </Button>
          <Button icon={Vibrate} onClick={() => void play(1, 1)}>
            Os dois
          </Button>
        </div>
      ) : (
        <p className="text-[13px] text-mute">Este controle não informa suporte a vibração.</p>
      )}
    </Card>
  )
}
