import { RotateCcw } from 'lucide-react'
import { useCallback, useEffect, useRef, useState } from 'react'
import { Badge, Button, Card, ErrorNote, Loading, Page, Segmented, Stat, Stats, Term, cn } from '@/components/ui'
import { useI18n } from '@/i18n'
import { num } from '@/lib/format'
import { api, errorText } from '@/lib/ipc'
import { toast } from '@/lib/toast'
import { useVisible } from '@/lib/window'
import type { KeysStatus } from '@/types/ipc'
import { HEIGHT, LAYOUTS, WIDTH, keyName, type LayoutId } from './keys'

/** They only exist on ABNT2: the "/ ?" key next to Shift and the "." of the numeric keypad. */
const ABNT_ONLY = [0x73, 0x7e]
const SAVED = 'alkaline.keyboard'

interface Held {
  code: number
  ms: number
}

/** Each query stays open in the backend and returns the moment there is a new key. */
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

/** While the screen is open, shortcuts such as Tab, F5 and Ctrl+K are just keys to test. */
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
  const { t, lang } = useI18n()
  const { data: d, held, error, reset } = useKeys()
  // Until the user picks one, the layout most common where the language is spoken.
  const [picked, setPicked] = useState(() => localStorage.getItem(SAVED) as LayoutId | null)
  const layout = picked ?? (lang === 'pt-BR' ? 'abnt2' : 'ansi')
  useKeyCapture()
  const choose = (l: LayoutId) => {
    localStorage.setItem(SAVED, l)
    setPicked(l)
  }
  const seen = d?.seen
  useEffect(() => {
    if (seen?.some((c) => ABNT_ONLY.includes(c))) setPicked('abnt2')
  }, [seen])

  return (
    <Page
      title={t('keyboard.title')}
      subtitle={t('keyboard.subtitle')}
      action={
        <>
          <Segmented
            label={t('keyboard.layout')}
            value={layout}
            onChange={choose}
            options={[
              { value: 'abnt2', label: 'ABNT2' },
              { value: 'ansi', label: t('keyboard.ansi') },
            ]}
          />
          <Button icon={RotateCcw} onClick={() => void reset()}>
            {t('gamepad.reset')}
          </Button>
        </>
      }
    >
      {d ? <View d={d} held={held} layout={layout} /> : error ? <ErrorNote error={error} /> : <Loading />}
    </Page>
  )
}

/** Space between two keys, in px. There is none after the last one of a row, so the keyboard ends where its card does. */
const GAP = 4
const at = (part: number) => `calc((100% + ${GAP}px) * ${part})`
const long = (part: number) => `calc((100% + ${GAP}px) * ${part} - ${GAP}px)`

function View({ d, held, layout }: { d: KeysStatus; held: Held | undefined; layout: LayoutId }) {
  const { t, rich } = useI18n()
  const keys = LAYOUTS[layout]
  const bad = new Map(d.chatter)
  const down = new Set(d.down)
  const seen = new Set(d.seen)
  const tested = keys.filter((k) => seen.has(k.code)).length
  const extra = d.seen.filter((c) => !keys.some((k) => k.code === c))
  return (
    <>
      <Card bodyClass="overflow-x-auto">
        <div data-raw className="@container relative w-full min-w-[560px]" style={{ aspectRatio: `${WIDTH} / ${HEIGHT}` }} aria-label={t('keyboard.onScreen')}>
          {keys.map((k) => (
            <div
              key={k.code}
              style={{ left: at(k.x / WIDTH), top: at(k.y / HEIGHT), width: long(k.w / WIDTH), height: long(k.h / HEIGHT) }}
              className={cn(
                'absolute flex flex-col justify-center overflow-hidden rounded-md border text-center leading-tight whitespace-nowrap transition-colors duration-75',
                // Long names on single-width keys need smaller letters.
                k.w <= 1 && k.label.length > 3 ? 'text-[clamp(7px,1.1cqw,12px)]' : 'text-[clamp(8px,1.35cqw,13px)]',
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
          ))}
        </div>
      </Card>
      <Card>
        <Stats className="grid-cols-2 lg:grid-cols-5">
          <Stat label={t('keyboard.tested')} value={t('keyboard.testedOf', { n: num(tested), total: num(keys.length) })} hint={extra.length ? t('keyboard.plus', { n: extra.length }) : undefined} />
          <Stat label={t('keyboard.atOnce')} value={num(d.down.length)} hint={t('keyboard.pressedNow')} />
          <Stat
            label={<Term k="NKRO">{t('keyboard.maxAtOnce')}</Term>}
            value={num(d.maxDown)}
            hint={d.maxDown > 6 ? t('keyboard.nkro') : d.maxDown === 6 ? t('keyboard.six') : t('keyboard.pressMany')}
          />
          <Stat label={t('keyboard.repeat')} value={d.repeat ? `${num(d.repeat.delayMs)} ms` : '—'} hint={d.repeat?.perSecond ? t('keyboard.repeatRate', { n: num(d.repeat.perSecond) }) : t('keyboard.holdKey')} />
          <Stat label={t('keyboard.last')} value={held ? `${num(held.ms)} ms` : '—'} hint={held ? t('keyboard.pressed', { key: keyName(held.code) }) : t('keyboard.heldTime')} />
        </Stats>
      </Card>
      <Card
        title={rich('keyboard.chatter', { term: <Term k="Chatter" /> })}
        action={<Badge tone={bad.size ? 'crit' : d.presses ? 'ok' : 'neutral'}>{bad.size ? t('keyboard.faulty', { n: bad.size }) : d.presses ? t('keyboard.noneSoFar') : t('keyboard.waiting')}</Badge>}
      >
        {bad.size === 0 ? (
          <p className="text-[13px] text-mute">{t('keyboard.chatterHint')}</p>
        ) : (
          <ul className="flex flex-wrap gap-2">
            {[...bad].map(([code, n]) => (
              <li key={code} className="num rounded-lg border border-crit/40 bg-crit/10 px-3 py-1.5 text-[13px]">
                <span className="font-medium">{keyName(code)}</span> · {t('keyboard.bounces', { n })}
              </li>
            ))}
          </ul>
        )}
        <p className="mt-4 text-[13px] text-mute">{t('keyboard.reserved')}</p>
      </Card>
    </>
  )
}
