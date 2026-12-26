import { Gamepad2, RotateCcw, Vibrate } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { Badge, Button, Card, Empty, Meter, Page, Segmented, Stat, Stats, cn, type BadgeTone } from '@/components/ui'
import { t, useI18n, type PlainKey } from '@/i18n'
import { num, pct } from '@/lib/format'
import { toast } from '@/lib/toast'
import { useVisible } from '@/lib/window'
import { circularity, coverage, driftLevel, emptyOutline, trace, type DriftLevel, type Outline } from './stick'

interface Pad {
  index: number
  id: string
  standard: boolean
  axes: number[]
  buttons: { pressed: boolean; value: number }[]
  rumble: boolean
}

/** Reads the controllers on every frame, only while the screen is visible. */
function usePads(): Pad[] {
  const { t } = useI18n()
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
          id: g.id.replace(/\s*\((?:.*GAMEPAD|.*Vendor:.*)\)\s*$/i, '') || t('gamepad.controller'),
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

/** Buttons of the standard mapping, in order. The entries in a list have a name to translate. */
const NAMES: (string | [PlainKey])[] = ['A', 'B', 'X', 'Y', 'LB', 'RB', 'LT', 'RT', ['gamepad.view'], ['gamepad.menu'], ['gamepad.leftClick'], ['gamepad.rightClick'], '↑', '↓', '←', '→', ['gamepad.guide']]

function buttonName(i: number, standard: boolean): string {
  const name = standard ? NAMES[i] : undefined
  return name === undefined ? t('gamepad.button', { n: i + 1 }) : typeof name === 'string' ? name : t(name[0])
}

export default function GamepadPage() {
  const { t } = useI18n()
  const pads = usePads()
  const [chosen, setChosen] = useState(0)
  const pad = pads.find((p) => p.index === chosen) ?? pads[0]
  return (
    <Page
      title={t('gamepad.controller')}
      subtitle={t('gamepad.subtitle')}
      action={pads.length > 1 && <Segmented label={t('gamepad.controller')} value={pad?.index ?? 0} onChange={setChosen} options={pads.map((p) => ({ value: p.index, label: `${p.index + 1}. ${p.id.slice(0, 22)}` }))} />}
    >
      {pad ? (
        <View key={`${pad.index}${pad.id}`} pad={pad} />
      ) : (
        <Card>
          <Empty icon={Gamepad2} title={t('gamepad.none')}>
            {t('gamepad.noneHint')}
          </Empty>
        </Card>
      )}
    </Page>
  )
}

function View({ pad }: { pad: Pad }) {
  const { t } = useI18n()
  const [round, setRound] = useState(0)
  const sticks = pad.axes.length >= 4 ? 2 : pad.axes.length >= 2 ? 1 : 0
  return (
    <>
      <Card
        title={pad.id}
        subtitle={pad.standard ? t('gamepad.standard') : t('gamepad.custom')}
        action={
          <Button size="sm" icon={RotateCcw} onClick={() => setRound((r) => r + 1)}>
            {t('gamepad.reset')}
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
              {buttonName(i, pad.standard)}
            </div>
          ))}
        </div>
      </Card>
      <div className="grid gap-5 lg:grid-cols-2">
        {Array.from({ length: sticks }, (_, i) => (
          <Stick key={`${i}/${round}`} title={i === 0 ? t('gamepad.leftStick') : t('gamepad.rightStick')} x={pad.axes[i * 2]!} y={pad.axes[i * 2 + 1]!} />
        ))}
      </div>
      <div className="grid gap-5 lg:grid-cols-2">
        {pad.standard && pad.buttons.length > 7 && <Triggers key={round} left={pad.buttons[6]!.value} right={pad.buttons[7]!.value} />}
        <Rumble pad={pad} />
      </div>
    </>
  )
}

const DRIFT: Record<DriftLevel, { label: PlainKey; tone: BadgeTone }> = {
  none: { label: 'gamepad.noDrift', tone: 'ok' },
  light: { label: 'gamepad.lightDrift', tone: 'warn' },
  bad: { label: 'gamepad.badDrift', tone: 'crit' },
}

const REST_MS = 3000

function Stick({ title, x, y }: { title: string; x: number; y: number }) {
  const { t } = useI18n()
  const [outline, setOutline] = useState<Outline>(emptyOutline)
  const [measuring, setMeasuring] = useState(false)
  const [drift, setDrift] = useState<number | null>(null)
  const last = useRef({ x, y })
  last.current = { x, y }

  useEffect(() => setOutline((o) => trace(o, x, y)), [x, y])

  // Measures for 3 s with the stick released and keeps the largest distance from the center.
  useEffect(() => {
    if (!measuring) return
    let max = 0
    const start = performance.now()
    const timer = setInterval(() => {
      max = Math.max(max, Math.hypot(last.current.x, last.current.y))
      if (performance.now() - start < REST_MS) return
      setDrift(max)
      setMeasuring(false)
    }, 16)
    return () => clearInterval(timer)
  }, [measuring])

  const err = circularity(outline)
  const size = 220
  const c = size / 2
  // Slack for controllers that go past the circle.
  const k = (c - 8) / 1.3
  const shape = outline
    .map((r, i) => {
      const a = ((i + 0.5) / outline.length) * 2 * Math.PI
      return `${c + Math.cos(a) * r * k},${c + Math.sin(a) * r * k}`
    })
    .join(' ')
  return (
    <Card title={title} action={drift !== null && <Badge tone={DRIFT[driftLevel(drift)].tone}>{t(DRIFT[driftLevel(drift)].label)}</Badge>}>
      <div className="flex flex-wrap items-center gap-8">
        <svg width={size} height={size} role="img" aria-label={`${title}: X ${num(x, 2)}, Y ${num(y, 2)}`} className="shrink-0">
          <circle cx={c} cy={c} r={k} fill="var(--track)" stroke="var(--line-strong)" />
          <line x1={c - k} x2={c + k} y1={c} y2={c} stroke="var(--line)" />
          <line y1={c - k} y2={c + k} x1={c} x2={c} stroke="var(--line)" />
          <polygon points={shape} fill="var(--fill)" fillOpacity="0.14" stroke="var(--fill)" strokeWidth="1.5" />
          <circle cx={c + x * k} cy={c + y * k} r="6" fill="var(--ink)" />
        </svg>
        <div className="flex min-w-0 flex-1 flex-col gap-4">
          <Stats className="grid-cols-2">
            <Stat label="Horizontal" value={num(x, 3)} />
            <Stat label="Vertical" value={num(y, 3)} />
            <Stat label={t('gamepad.restDrift')} value={drift === null ? '—' : pct(drift * 100, 1)} hint={drift === null ? t('audio.notMeasured') : t('gamepad.ofTravel')} />
            <Stat label={t('gamepad.circle')} value={err === null ? '—' : pct(err, 1)} hint={err === null ? t('gamepad.lap', { n: pct(coverage(outline) * 100) }) : err > 15 ? t('gamepad.square') : t('gamepad.common')} />
          </Stats>
          <div>
            <Button size="sm" busy={measuring} onClick={() => setMeasuring(true)}>
              {measuring ? t('gamepad.letGo') : t('gamepad.measure')}
            </Button>
          </div>
        </div>
      </div>
      <p className="mt-3 text-[13px] text-mute">{t('gamepad.stickHint')}</p>
    </Card>
  )
}

function Triggers({ left, right }: { left: number; right: number }) {
  const { t } = useI18n()
  const [max, setMax] = useState([0, 0])
  useEffect(() => setMax((m) => (left > m[0]! || right > m[1]! ? [Math.max(m[0]!, left), Math.max(m[1]!, right)] : m)), [left, right])
  return (
    <Card title={t('gamepad.triggers')} subtitle={t('gamepad.triggersHint')}>
      <div className="flex flex-col gap-4">
        {([['gamepad.leftTrigger', left, max[0]!], ['gamepad.rightTrigger', right, max[1]!]] as const).map(([label, v, m]) => (
          <div key={label}>
            <div className="mb-1.5 flex justify-between text-[13px]">
              <span className="text-mute">{t(label)}</span>
              <span className="num">
                {pct(v * 100)} <span className="text-mute">{t('gamepad.highest', { n: pct(m * 100) })}</span>
              </span>
            </div>
            <Meter value={v * 100} label={t(label)} />
          </div>
        ))}
      </div>
    </Card>
  )
}

function Rumble({ pad }: { pad: Pad }) {
  const { t } = useI18n()
  const play = async (strong: number, weak: number) => {
    const act = navigator.getGamepads()[pad.index]?.vibrationActuator
    try {
      const r = await act?.playEffect('dual-rumble', { duration: 700, strongMagnitude: strong, weakMagnitude: weak })
      if (r !== 'complete' && r !== 'preempted') toast.info(t('gamepad.rumbleRefused'))
    } catch {
      toast.info(t('gamepad.rumbleMode'))
    }
  }
  return (
    <Card title={t('gamepad.vibration')} subtitle={t('gamepad.vibrationHint')}>
      {pad.rumble ? (
        <div className="flex flex-wrap gap-2">
          <Button icon={Vibrate} onClick={() => void play(1, 0)}>
            {t('gamepad.strong')}
          </Button>
          <Button icon={Vibrate} onClick={() => void play(0, 1)}>
            {t('gamepad.weak')}
          </Button>
          <Button icon={Vibrate} onClick={() => void play(1, 1)}>
            {t('audio.both')}
          </Button>
        </div>
      ) : (
        <p className="text-[13px] text-mute">{t('gamepad.noRumble')}</p>
      )}
    </Card>
  )
}
