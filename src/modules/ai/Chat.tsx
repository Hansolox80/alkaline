import { ArrowUp, ChevronDown, Copy, FileDown, MessageSquarePlus, RotateCcw, SlidersHorizontal, Square } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { Card, cn, IconButton, Note, TextArea } from '@/components/ui'
import { useI18n, type I18n } from '@/i18n'
import { copy } from '@/lib/copy'
import { useFollow } from '@/lib/follow'
import { facts, mem, num, stamp } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import { saveFile } from '@/lib/save'
import { createStore, persisted, useStore } from '@/lib/store'
import type { AiStats } from '@/types/ai'
import { ServerAlerts } from './Alerts'
import { tokens, wait } from './format'
import { Markdown } from './Markdown'
import { SamplingPanel } from './Sampling'
import { Ending, useAiSettings } from './shared'
import { again, fresh, send, stop, talk, target } from './talk'
import { nameOf, TargetSelect, useFirst, useIsOpen, useTargets } from './targets'
import { taken, toJson, toMarkdown, type Turn } from './transcript'

const prefs = persisted('ai-chat', { panel: false })
/** The conversation takes the room that is left in the window, and never less than this: what doesn't fit scrolls inside. */
const LEAST = 400
/** What was being written, for when the person goes to another tab and comes back. */
const draft = createStore('')

/** The numbers of an answer: speed, wait, tokens in the conversation and memory of the card. */
export function numbers(t: I18n['t'], s: AiStats | undefined, context?: number | null, vram?: number | null): string[] {
  if (!s) return []
  const used = (s.prompt ?? 0) + (s.tokens ?? 0)
  return [
    s.speed !== null && tokens(s.speed),
    s.first !== null && t('ai.chat.first', { time: wait(t, s.first) }),
    // A model that was already in the memory takes a few milliseconds.
    s.load !== null && s.load >= 0.5 && t('ai.chat.opened', { time: wait(t, s.load * 1000) }),
    used > 0 && (context ? t('ai.chat.used', { n: num(used), total: num(context) }) : t('ai.chat.usedOnly', { n: used })),
    vram != null && vram > 0 && t('ai.chat.vram', { size: mem(vram) }),
  ].filter((x) => x !== false)
}

export function ChatView() {
  const { t } = useI18n()
  const s = useStore(talk)
  const to = useStore(target)
  const { panel } = useStore(prefs)
  const all = useTargets()
  const settings = useAiSettings()
  const server = useApi('ai.server', undefined, { every: 3000 })
  const open = useIsOpen(to, server.data)
  useFirst(all, to, target.set)
  const name = nameOf(all, to)
  const busy = s.phase !== 'idle'
  const ask = (text: string) => to && void send(text, to, name)
  const file = () => ({ name: `alkaline_chat_${stamp()}`, title: t('ai.chat.file', { name: s.turns.findLast((x) => x.name)?.name ?? name }) })
  const saveMd = () => {
    const f = file()
    const md = toMarkdown(s.turns, { title: f.title, you: t('ai.chat.you'), foot: t('ai.chat.offline'), numbers: (x) => facts(numbers(t, x.stats, x.context, x.vram)) })
    void saveFile('md', f.name, md)
  }
  const saveJson = () => void saveFile('json', file().name, toJson('chat', { system: s.system ?? settings?.sampling.system ?? '', turns: s.turns }))
  const used = taken(s.turns.at(-1))
  return (
    <div {...(!panel && { 'data-fills': LEAST })} style={{ gridTemplateRows: `minmax(${LEAST}px, 1fr)` }} className={cn('grid flex-1 gap-5', panel && 'xl:grid-cols-[minmax(0,1fr)_320px]')}>
      <Card
        title={t('ai.chat.title')}
        info={t('ai.chat.about')}
        className="[contain:size]"
        action={
          <>
            <TargetSelect all={all} label={t('ai.to.label')} value={to} onChange={target.set} disabled={busy} className="w-72 2xl:w-96" />
            {s.turns.length > 0 && (
              <>
                <IconButton size="md" icon={MessageSquarePlus} label={t('ai.chat.new')} disabled={busy} onClick={() => fresh()} />
                <Export disabled={busy} onMd={saveMd} onJson={saveJson} />
              </>
            )}
            <IconButton size="md" icon={SlidersHorizontal} label={t('ai.sample.show')} aria-pressed={panel} className={cn(panel && 'bg-pill text-ink')} onClick={() => prefs.set((p) => ({ ...p, panel: !p.panel }))} />
          </>
        }
      >
        <ServerAlerts s={server.data} />
        <Turns turns={s.turns} phase={s.phase} reading={s.reading} onAgain={() => to && void again(to, name)} onIdea={ask} ready={Boolean(to)} open={open} />
        {s.system && <p className="mt-2 text-[12.5px] text-mute">{t('ai.chat.special')}</p>}
        {!busy && used > 0.85 && (
          <div className="mt-2">
            <Note tone="warn">{t('ai.chat.full', { pct: num(used * 100) })}</Note>
          </div>
        )}
        <Composer busy={busy} ready={Boolean(to)} onSend={ask} />
      </Card>
      {panel && settings && <SamplingPanel saved={settings.sampling} className="xl:[contain:size]" />}
    </div>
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

function Turns({ turns, phase, reading, ready, open, onAgain, onIdea }: { turns: Turn[]; phase: string; reading: [number, number] | null; ready: boolean; open: boolean; onAgain: () => void; onIdea: (text: string) => void }) {
  const { t } = useI18n()
  // A new question always shows its answer.
  const end = useFollow<HTMLDivElement>(true, turns.length)
  if (!turns.length)
    return (
      <div className="flex min-h-0 flex-1 flex-col items-center justify-center-safe gap-4 overflow-y-auto text-center [scrollbar-gutter:stable_both-edges]">
        <div>
          <div className="font-medium">{t('ai.chat.empty')}</div>
          <div className="mt-1 text-[13px] text-mute">{t(open ? 'ai.chat.emptyReady' : 'ai.chat.emptyHint')}</div>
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
    <div {...end} className="scroll-aside min-h-0 flex-1">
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
      {x.thinking && <Thinking text={x.thinking} live={live && !x.content} />}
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
      {!live && <Ending x={x} />}
      {!live && x.think === false && x.thinking?.trim() && <p className="text-[13px] text-mute">{t('ai.chat.alwaysThinks')}</p>}
      <div className="flex min-h-8 items-center gap-1 text-[12.5px] text-mute">
        <span className="num mr-1" data-tip={s?.approx ? t('ai.chat.approx') : undefined}>
          {facts([...numbers(t, s, x.context, x.vram), !live && s?.end === 'stopped' && t('ai.chat.stopped')])}
        </span>
        {!live && x.content && <IconButton icon={Copy} label={t('ai.common.copy')} onClick={() => void copy(x.content, t('ai.common.copied'))} />}
        {onAgain && <IconButton icon={RotateCcw} label={t('ai.chat.again')} onClick={onAgain} />}
      </div>
    </div>
  )
}

/** What the model thought before the answer: open while it thinks, unless the person chose otherwise. */
function Thinking({ text, live }: { text: string; live: boolean }) {
  const { t } = useI18n()
  const [chosen, setChosen] = useState<boolean | null>(null)
  const open = chosen ?? live
  const end = useFollow<HTMLDivElement>(live)
  return (
    <div className="rounded-lg border border-line-soft bg-pill-hover/50 text-[13px] text-mute">
      <button type="button" aria-expanded={open} onClick={() => setChosen(!open)} className="flex h-9 w-full items-center justify-between gap-3 px-3 text-left hover:text-ink">
        {t('ai.chat.thinking')}
        <ChevronDown size={15} className={cn('shrink-0 text-faint transition-transform', open && 'rotate-180')} aria-hidden />
      </button>
      {open && (
        <div {...end} className="selectable max-h-56 overflow-y-auto pr-0.5 pb-2.5 pl-3 leading-5 break-words whitespace-pre-wrap [scrollbar-gutter:stable]">
          {text.trim()}
        </div>
      )}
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
        className="block max-h-[180px] min-h-11 pr-14 leading-[22px] [&::-webkit-scrollbar-track]:mb-11"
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
