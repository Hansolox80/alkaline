import { ArrowUp, Copy, FileDown, MessageSquarePlus, RotateCcw, SlidersHorizontal, Square, X } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { Button, Card, cn, IconButton, Note, TextArea } from '@/components/ui'
import { useI18n, type I18n } from '@/i18n'
import { copy } from '@/lib/copy'
import { fail } from '@/lib/fail'
import { mem, num, stamp } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { saveFile } from '@/lib/save'
import { createStore, persisted, useStore } from '@/lib/store'
import type { AiStats } from '@/types/ai'
import { ServerAlerts } from './Alerts'
import { tokens, wait } from './format'
import { Markdown } from './Markdown'
import { SamplingPanel } from './Sampling'
import { Needs, useAiSettings, useEngine } from './shared'
import { again, fresh, send, stop, talk, type Target } from './talk'
import { nameOf, TargetSelect, useFirst, useTargets } from './targets'
import { toJson, toMarkdown, type Turn } from './transcript'

/** Who answers, shared by the views of the Playground. */
export const target = createStore<Target | null>(null)
const prefs = persisted('aiChat', { panel: true })
/** What was being written, for when the person goes to another tab and comes back. */
const draft = createStore('')

/** The numbers of an answer: speed, wait, tokens in the conversation and memory of the card. */
export function numbers(t: I18n['t'], s: AiStats | undefined, context?: number | null, vram?: number | null): string[] {
  if (!s) return []
  const used = (s.prompt ?? 0) + (s.tokens ?? 0)
  return [
    s.speed !== null && tokens(s.speed),
    s.first !== null && t('ai.chat.first', { time: wait(t, s.first) }),
    used > 0 && (context ? t('ai.chat.used', { n: num(used), total: num(context) }) : t('ai.chat.usedOnly', { n: num(used) })),
    vram != null && vram > 0 && t('ai.chat.vram', { size: mem(vram) }),
  ].filter((x) => x !== false)
}

export function ChatView() {
  const { t } = useI18n()
  const s = useStore(talk)
  const to = useStore(target)
  const { panel } = useStore(prefs)
  const all = useTargets()
  const engine = useEngine()
  const settings = useAiSettings()
  const server = useApi('ai.server', undefined, { every: 3000 })
  useFirst(all, to, target.set)
  const name = nameOf(all, to)
  const busy = s.phase !== 'idle'
  const ask = (text: string) => to && void send(text, to, name)
  const file = () => ({ name: `alkaline_chat_${stamp()}`, title: t('ai.chat.file', { name: s.turns.findLast((x) => x.name)?.name ?? name }) })
  const saveMd = () => {
    const f = file()
    const md = toMarkdown(s.turns, { title: f.title, you: t('ai.chat.you'), foot: t('ai.chat.offline'), numbers: (x) => numbers(t, x.stats, x.context, x.vram).join(' · ') })
    void saveFile('md', f.name, md)
  }
  const saveJson = () => void saveFile('json', file().name, toJson('chat', { system: s.system ?? settings?.sampling.system ?? '', turns: s.turns }))
  const last = s.turns.at(-1)
  const used = last?.stats && last.context ? ((last.stats.prompt ?? 0) + (last.stats.tokens ?? 0)) / last.context : 0
  return (
    <div className={cn('grid items-start gap-5', panel && 'xl:grid-cols-[minmax(0,1fr)_320px]')}>
      <Card
        title={t('ai.chat.title')}
        subtitle={t('ai.chat.about')}
        className="h-[calc(100vh-268px)] min-h-[460px]"
        action={
          <>
            {s.turns.length > 0 && (
              <>
                <IconButton icon={MessageSquarePlus} label={t('ai.chat.new')} disabled={busy} onClick={() => fresh()} />
                <Export disabled={busy} onMd={saveMd} onJson={saveJson} />
              </>
            )}
            <IconButton icon={SlidersHorizontal} label={t('ai.sample.show')} aria-pressed={panel} className={cn(panel && 'bg-pill text-ink')} onClick={() => prefs.set((p) => ({ ...p, panel: !p.panel }))} />
          </>
        }
      >
        <div className="mb-3 flex items-center gap-2">
          <TargetSelect all={all} label={t('ai.to.label')} value={to} onChange={target.set} disabled={busy} className="flex-1" />
          {server.data?.phase === 'ready' && <Close busy={busy} refresh={server.refresh} />}
        </div>
        <ServerAlerts s={server.data} />
        <Needs engine={engine} />
        <Turns turns={s.turns} phase={s.phase} reading={s.reading} onAgain={() => to && void again(to, name)} onIdea={ask} ready={Boolean(to)} />
        {s.system && <p className="mt-2 text-[12.5px] text-mute">{t('ai.chat.special')}</p>}
        {!busy && used > 0.85 && (
          <div className="mt-2">
            <Note tone="warn">{t('ai.chat.full', { pct: num(used * 100) })}</Note>
          </div>
        )}
        <Composer busy={busy} ready={Boolean(to)} onSend={ask} />
      </Card>
      {panel && settings && <SamplingPanel saved={settings.sampling} />}
    </div>
  )
}

/** The model stays in the memory after the conversation. This button gives the memory back. */
function Close({ busy, refresh }: { busy: boolean; refresh: () => Promise<void> }) {
  const { t } = useI18n()
  const [closing, setClosing] = useState(false)
  const close = async () => {
    setClosing(true)
    await api('ai.serverStop').catch(fail)
    await refresh()
    setClosing(false)
  }
  return (
    <Button icon={X} disabled={busy} busy={closing} tip={t('ai.chat.closeTip')} onClick={() => void close()}>
      {t('ai.chat.closeServer')}
    </Button>
  )
}

export function Export({ disabled, onMd, onJson }: { disabled: boolean; onMd: () => void; onJson: () => void }) {
  const { t } = useI18n()
  return (
    <span className="inline-flex items-center rounded-lg border border-line bg-pill" data-tip={t('ai.chat.export')}>
      <FileDown size={15} strokeWidth={1.75} className="ml-2.5 text-mute" aria-hidden />
      {(['Md', 'Json'] as const).map((k) => (
        <button key={k} type="button" disabled={disabled} onClick={k === 'Md' ? onMd : onJson} className="h-7 px-2 text-[12.5px] font-medium text-mute last:pr-2.5 hover:text-ink disabled:opacity-45" aria-label={`${t('ai.chat.export')}: ${t(`ai.chat.export${k}`)}`}>
          {t(`ai.chat.export${k}`)}
        </button>
      ))}
    </span>
  )
}

const IDEAS = ['idea1', 'idea2', 'idea3'] as const

function Turns({ turns, phase, reading, ready, onAgain, onIdea }: { turns: Turn[]; phase: string; reading: [number, number] | null; ready: boolean; onAgain: () => void; onIdea: (text: string) => void }) {
  const { t } = useI18n()
  const box = useRef<HTMLDivElement>(null)
  /** Follows the answer until the person scrolls up to read. */
  const follow = useRef(true)
  useEffect(() => {
    const el = box.current
    if (el && follow.current) el.scrollTop = el.scrollHeight
  }, [turns, phase])
  // A new question always shows its answer.
  useEffect(() => {
    follow.current = true
  }, [turns.length])
  if (!turns.length)
    return (
      <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-4 overflow-y-auto text-center">
        <div>
          <div className="font-medium">{t('ai.chat.empty')}</div>
          <div className="mt-1 text-[13px] text-mute">{t('ai.chat.emptyHint')}</div>
        </div>
        <div className="flex max-w-xl flex-wrap justify-center gap-2">
          {IDEAS.map((i) => (
            <button key={i} type="button" disabled={!ready} onClick={() => onIdea(t(`ai.chat.${i}`))} className="rounded-lg border border-line bg-pill-hover px-3 py-2 text-left text-[13px] text-mute transition-colors hover:border-line-strong hover:text-ink disabled:opacity-45">
              {t(`ai.chat.${i}`)}
            </button>
          ))}
        </div>
      </div>
    )
  return (
    <div
      ref={box}
      className="-mr-2 min-h-0 flex-1 overflow-y-auto pr-3"
      onScroll={(e) => {
        const el = e.currentTarget
        follow.current = el.scrollHeight - el.scrollTop - el.clientHeight < 60
      }}
    >
      <ol className="flex flex-col gap-5 py-2">
        {turns.map((x, i) => {
          const live = i === turns.length - 1 && phase !== 'idle'
          return (
            <li key={i} className={cn('flex min-w-0 flex-col', x.role === 'user' && 'items-end')}>
              {x.role === 'user' ? (
                <div className="selectable max-w-[80%] rounded-xl border border-line bg-pill px-3.5 py-2.5 text-[14px] leading-[22px] break-words whitespace-pre-wrap">{x.content}</div>
              ) : (
                <Answer x={x} live={live} phase={phase} reading={reading} {...(i === turns.length - 1 && !live && { onAgain })} />
              )}
            </li>
          )
        })}
      </ol>
    </div>
  )
}

function Answer({ x, live, phase, reading, onAgain }: { x: Turn; live: boolean; phase: string; reading: [number, number] | null; onAgain?: () => void }) {
  const { t } = useI18n()
  const s = x.stats
  return (
    <div className="flex min-w-0 flex-col gap-2">
      <div className="text-[12.5px] text-mute">{x.name}</div>
      {x.thinking && (
        <details className="rounded-lg border border-line-soft bg-pill-hover/50 px-3 py-2 text-[13px] text-mute" open={live && !x.content}>
          <summary className="cursor-pointer select-none">{t('ai.chat.thinking')}</summary>
          <div className="selectable mt-2 max-h-56 overflow-y-auto leading-5 break-words whitespace-pre-wrap">{x.thinking.trim()}</div>
        </details>
      )}
      {x.content ? (
        <Markdown text={x.content} />
      ) : (
        live && (
          <p role="status" className="num text-[13px] text-mute">
            {phase === 'opening' ? t('ai.chat.opening') : reading && reading[1] > 0 ? t('ai.chat.readingOf', { n: num(reading[0]), total: num(reading[1]) }) : phase === 'reading' ? t('ai.chat.reading') : null}
          </p>
        )
      )}
      {x.error && <Note tone="crit">{x.error}</Note>}
      {!live && !x.error && !x.content && s?.end !== 'stopped' && <p className="text-[13px] text-mute">{t('ai.chat.nothing')}</p>}
      {!live && s?.end === 'length' && <p className="text-[13px] text-warn">{t('ai.chat.cut', { n: num(s.tokens ?? 0) })}</p>}
      <div className="flex min-h-8 items-center gap-1 text-[12.5px] text-mute">
        <span className="num mr-1" data-tip={s?.approx ? t('ai.chat.approx') : undefined}>
          {[...numbers(t, s, x.context, x.vram), !live && s?.end === 'stopped' && t('ai.chat.stopped')].filter(Boolean).join(' · ')}
        </span>
        {!live && x.content && <IconButton icon={Copy} size={14} label={t('ai.common.copy')} onClick={() => void copy(x.content, t('ai.common.copied'))} />}
        {onAgain && <IconButton icon={RotateCcw} size={14} label={t('ai.chat.again')} onClick={onAgain} />}
      </div>
    </div>
  )
}

function Composer({ busy, ready, onSend }: { busy: boolean; ready: boolean; onSend: (text: string) => void }) {
  const { t } = useI18n()
  const text = useStore(draft)
  const box = useRef<HTMLTextAreaElement>(null)
  // Grows with the text up to eight lines.
  useEffect(() => {
    const el = box.current
    if (!el) return
    el.style.height = 'auto'
    el.style.height = `${Math.min(180, el.scrollHeight + 2)}px`
  }, [text])
  const go = () => {
    if (busy || !ready || !text.trim()) return
    draft.set('')
    onSend(text.trim())
  }
  return (
    <div className="relative mt-3">
      <TextArea
        ref={box}
        rows={1}
        aria-label={t('ai.chat.placeholder')}
        placeholder={t('ai.chat.placeholder')}
        className="block max-h-[180px] min-h-11 pr-14 leading-[22px]"
        value={text}
        onChange={(e) => draft.set(e.target.value)}
        onKeyDown={(e) => {
          // In languages written with an editor, Enter also confirms the word.
          if (e.key !== 'Enter' || e.shiftKey || e.nativeEvent.isComposing) return
          e.preventDefault()
          go()
        }}
      />
      <button
        type="button"
        aria-label={busy ? t('ai.chat.stop') : t('ai.chat.send')}
        data-tip={busy ? t('ai.chat.stop') : t('ai.chat.send')}
        disabled={!busy && (!ready || !text.trim())}
        onClick={busy ? stop : go}
        className="absolute right-1.5 bottom-1.5 inline-flex size-8 items-center justify-center rounded-lg bg-ink text-canvas transition-opacity disabled:opacity-30"
      >
        {busy ? <Square size={13} fill="currentColor" /> : <ArrowUp size={17} strokeWidth={2.2} />}
      </button>
    </div>
  )
}
