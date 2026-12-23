import { RotateCcw } from 'lucide-react'
import { useCallback, useEffect, useRef, useState } from 'react'
import { Badge, Button, Card, ErrorNote, Loading, Page, Segmented, Stat, Term, cn } from '@/components/ui'
import { num, plural } from '@/lib/format'
import { api, errorText, useVisible } from '@/lib/ipc'
import { toast } from '@/lib/toast'
import type { KeysStatus } from '@/types/ipc'
import { HEIGHT, LAYOUTS, WIDTH, keyName, type LayoutId } from './keys'

/** Só existem no ABNT2: a tecla "/ ?" ao lado do Shift e o "." do teclado numérico. */
const ABNT_ONLY = [0x73, 0x7e]
const SAVED = 'alkaline.teclado'

interface Held {
  code: number
  ms: number
}

/** Cada consulta fica aberta no backend e volta no instante em que há tecla nova. */
function useKeys(): { data: KeysStatus | undefined; held: Held | undefined; error: unknown; reset: () => Promise<void> } {
  const [data, setData] = useState<KeysStatus>()
  const [held, setHeld] = useState<Held>()
  const [error, setError] = useState<unknown>()
  const visible = useVisible()
  const seq = useRef(0)
  useEffect(() => {
    if (!visible) return
    let alive = true
    let first = true
    const loop = async () => {
      while (alive) {
        try {
          const r = await api('peripherals.keys', { since: seq.current, wait: !first })
          if (!alive) return
          if (first || r.seq !== seq.current) setData(r)
          const up = r.events.findLast((e) => e.up && e.ms !== null)
          if (up) setHeld({ code: up.code, ms: up.ms! })
          first = false
          seq.current = r.seq
          setError(undefined)
        } catch (e) {
          if (!alive) return
          setError(e)
          await new Promise((r) => setTimeout(r, 1500))
        }
      }
    }
    void loop()
    return () => {
      alive = false
    }
  }, [visible])
  const reset = useCallback(async () => {
    try {
      await api('peripherals.keysReset')
      setHeld(undefined)
      setData((d) => d && { ...d, down: [], seen: [], maxDown: 0, presses: 0, chatter: [], repeat: null, events: [] })
    } catch (e) {
      toast.error(errorText(e))
    }
  }, [])
  return { data, held, error, reset }
}

/** Enquanto a tela está aberta, atalhos como Tab, F5 e Ctrl+K são só teclas a testar. */
function useKeyCapture() {
  useEffect(() => {
    const stop = (e: KeyboardEvent) => {
      e.preventDefault()
      e.stopImmediatePropagation()
    }
    window.addEventListener('keydown', stop, true)
    window.addEventListener('keyup', stop, true)
    return () => {
      window.removeEventListener('keydown', stop, true)
      window.removeEventListener('keyup', stop, true)
    }
  }, [])
}

export default function Keyboard() {
  const { data: d, held, error, reset } = useKeys()
  const [layout, setLayout] = useState<LayoutId>(() => (localStorage.getItem(SAVED) === 'ansi' ? 'ansi' : 'abnt2'))
  useKeyCapture()
  const choose = (l: LayoutId) => {
    localStorage.setItem(SAVED, l)
    setLayout(l)
  }
  const seen = d?.seen
  useEffect(() => {
    if (seen?.some((c) => ABNT_ONLY.includes(c))) setLayout('abnt2')
  }, [seen])

  return (
    <Page
      title="Teclado"
      subtitle="Aperte todas as teclas. As testadas ficam marcadas e as defeituosas aparecem abaixo."
      action={
        <>
          <Segmented
            label="Padrão do teclado"
            value={layout}
            onChange={choose}
            options={[
              { value: 'abnt2', label: 'ABNT2' },
              { value: 'ansi', label: 'ANSI (americano)' },
            ]}
          />
          <Button icon={RotateCcw} onClick={() => void reset()}>
            Zerar
          </Button>
        </>
      }
    >
      {d ? <View d={d} held={held} layout={layout} /> : error ? <ErrorNote error={error} /> : <Loading />}
    </Page>
  )
}

function View({ d, held, layout }: { d: KeysStatus; held: Held | undefined; layout: LayoutId }) {
  const keys = LAYOUTS[layout]
  const bad = new Map(d.chatter)
  const down = new Set(d.down)
  const seen = new Set(d.seen)
  const tested = keys.filter((k) => seen.has(k.code)).length
  const extra = d.seen.filter((c) => !keys.some((k) => k.code === c))
  return (
    <>
      <Card bodyClass="overflow-x-auto">
        <div className="relative w-full min-w-[820px]" style={{ aspectRatio: `${WIDTH} / ${HEIGHT}` }} aria-label="Teclado na tela">
          {keys.map((k) => (
            <div
              key={k.code}
              className="absolute p-[2px]"
              style={{ left: `${(k.x / WIDTH) * 100}%`, top: `${(k.y / HEIGHT) * 100}%`, width: `${(k.w / WIDTH) * 100}%`, height: `${(k.h / HEIGHT) * 100}%` }}
            >
              <div
                className={cn(
                  'flex h-full flex-col justify-center overflow-hidden rounded-md border px-0.5 text-center leading-tight whitespace-nowrap transition-colors duration-75',
                  // Nomes longos em teclas de tamanho simples precisam de letra menor.
                  k.w <= 1 && k.label.length > 3 ? 'text-[clamp(8.5px,0.76vw,12px)]' : 'text-[clamp(10px,0.9vw,13px)]',
                  bad.has(k.code)
                    ? 'border-crit/60 bg-crit/15 text-crit'
                    : down.has(k.code)
                      ? 'border-transparent bg-ink text-canvas'
                      : seen.has(k.code)
                        ? 'border-ok-2/50 bg-ok-2/15 text-ink'
                        : 'border-line bg-track/60 text-mute',
                )}
              >
                {k.top && <span className="opacity-60">{k.top}</span>}
                <span>{k.label}</span>
              </div>
            </div>
          ))}
        </div>
      </Card>
      <Card>
        <div className="grid grid-cols-2 gap-6 lg:grid-cols-5">
          <Stat label="Teclas testadas" value={`${num(tested)} de ${num(keys.length)}`} hint={extra.length ? `mais ${plural(extra.length, 'tecla extra', 'teclas extras')}` : undefined} />
          <Stat label="Ao mesmo tempo" value={num(d.down.length)} hint="pressionadas agora" />
          <Stat
            label={<Term k="NKRO">Máximo simultâneo</Term>}
            value={num(d.maxDown)}
            hint={d.maxDown > 6 ? 'NKRO: sem limite de 6 teclas' : d.maxDown === 6 ? 'pelo menos 6 teclas' : 'aperte quantas conseguir'}
          />
          <Stat label="Atraso da repetição" value={d.repeat ? `${num(d.repeat.delayMs)} ms` : '—'} hint={d.repeat?.perSecond ? `depois, ${num(d.repeat.perSecond)} por segundo` : 'segure uma tecla'} />
          <Stat label="Último toque" value={held ? `${num(held.ms)} ms` : '—'} hint={held ? `${keyName(held.code)} pressionada` : 'tempo com a tecla abaixada'} />
        </div>
      </Card>
      <Card
        title={
          <>
            Toques duplicados (<Term k="Chatter" />)
          </>
        }
        action={<Badge tone={bad.size ? 'crit' : d.presses ? 'ok' : 'neutral'}>{bad.size ? plural(bad.size, 'tecla com defeito', 'teclas com defeito') : d.presses ? 'Nenhum até agora' : 'Aguardando toques'}</Badge>}
      >
        {bad.size === 0 ? (
          <p className="text-[13px] text-mute">Aperte cada tecla algumas vezes, sem pressa. Se um toque for registrado duas vezes, a tecla aparece aqui.</p>
        ) : (
          <ul className="flex flex-wrap gap-2">
            {[...bad].map(([code, n]) => (
              <li key={code} className="num rounded-lg border border-crit/40 bg-crit/10 px-3 py-1.5 text-[13px]">
                <span className="font-medium">{keyName(code)}</span> · {plural(n, 'repique', 'repiques')}
              </li>
            ))}
          </ul>
        )}
        <p className="mt-4 text-[13px] text-mute">Combinações reservadas pelo Windows, como Win + L e Ctrl + Alt + Del, continuam funcionando durante o teste.</p>
      </Card>
    </>
  )
}
