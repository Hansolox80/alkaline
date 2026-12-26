import { Square, Swords } from 'lucide-react'
import { useEffect } from 'react'
import { Badge, Button, Card, Note, TextArea } from '@/components/ui'
import { useI18n } from '@/i18n'
import { useFollow } from '@/lib/follow'
import { mem, num, stamp } from '@/lib/format'
import { useJob } from '@/lib/job'
import { saveFile } from '@/lib/save'
import { createStore, useStore } from '@/lib/store'
import type { AiArena } from '@/types/ai'
import { Export } from './Chat'
import { tokens, wait } from './format'
import { Markdown } from './Markdown'
import { sameTarget, type Target } from './runtimes'
import { Ending, Field } from './shared'
import { target } from './talk'
import { TargetSelect, useFirst, useTargets } from './targets'
import { toJson } from './transcript'

type Side = AiArena['sides'][number]

/** The choices stay when the person goes to another tab. */
const form = createStore<{ prompt: string; b: Target | null }>({ prompt: '', b: null })

export function ArenaView() {
  const { t } = useI18n()
  const { prompt, b } = useStore(form)
  const a = useStore(target)
  const all = useTargets(true)
  const job = useJob('ai.arena', 'ai.arenaStart', 'ai.arenaStop', 250)
  useFirst(all, a, target.set)
  const r = job.data
  // The first visit suggests a different opponent.
  const other = all.options.find((o) => !sameTarget(o.target, a))?.target
  const missing = b === null && other !== undefined && a !== null
  useEffect(() => {
    if (missing) form.set((f) => ({ ...f, b: other! }))
  }, [missing])
  const sides = r?.sides ?? []
  const speeds = sides.map((s) => (s.phase === 'done' ? s.stats.speed : null))
  const faster = speeds.length === 2 && speeds[0] != null && speeds[1] != null && Math.abs(speeds[0] - speeds[1]) / Math.max(speeds[0], speeds[1]) > 0.03 ? (speeds[0] > speeds[1] ? 0 : 1) : null
  const title = t('ai.arena.file', { a: sides[0]?.name ?? 'A', b: sides[1]?.name ?? 'B' })
  const saveMd = () => {
    const rows: [string, (s: Side) => string][] = [
      [t('ai.arena.speed'), (s) => (s.stats.speed === null ? '—' : tokens(s.stats.speed))],
      [t('ai.term.ttft.name'), (s) => (s.stats.first === null ? '—' : wait(t, s.stats.first))],
      [t('ai.arena.vram'), (s) => (s.vram === null ? '—' : mem(s.vram))],
      [t('ai.arena.length'), (s) => (s.stats.tokens === null ? '—' : t('ai.chat.usedOnly', { n: num(s.stats.tokens) }))],
    ]
    const head = `| | ${sides.map((s) => s.name).join(' | ')} |\n|---|${sides.map(() => '---:|').join('')}`
    const table = [head, ...rows.map(([name, of]) => `| ${name} | ${sides.map(of).join(' | ')} |`)].join('\n')
    const md = [`# ${title}`, `## ${t('ai.arena.question')}`, r!.prompt, table, ...sides.flatMap((s) => [`## ${s.name}`, s.text.trim() || (s.error ? `> ${s.error}` : '—')]), '---', t('ai.chat.offline')].join('\n\n')
    void saveFile('md', `alkaline_arena_${stamp()}`, md + '\n')
  }
  const saveJson = () => void saveFile('json', `alkaline_arena_${stamp()}`, toJson('arena', { prompt: r!.prompt, seed: r!.seed, sides }))
  return (
    <Card title={t('ai.arena.title')} info={t('ai.arena.about')} action={!job.running && sides.some((s) => s.text) && <Export disabled={false} onMd={saveMd} onJson={saveJson} />}>
      <div className="flex flex-col gap-4">
        <Field label={t('ai.arena.question')}>
          <TextArea aria-label={t('ai.arena.question')} rows={3} maxLength={20_000} placeholder={t('ai.arena.placeholder')} value={prompt} disabled={job.running} onChange={(e) => form.set((f) => ({ ...f, prompt: e.target.value }))} />
        </Field>
        <div className="flex flex-wrap items-end gap-4">
          <Field label={t('ai.arena.sideA')} className="min-w-56 flex-1">
            <TargetSelect all={all} label={t('ai.arena.sideA')} value={a} onChange={target.set} disabled={job.running} className="w-full" />
          </Field>
          <Field label={t('ai.arena.sideB')} className="min-w-56 flex-1">
            <TargetSelect all={all} label={t('ai.arena.sideB')} value={b} onChange={(b) => form.set((f) => ({ ...f, b }))} disabled={job.running} className="w-full" />
          </Field>
          {job.running ? (
            <Button variant="danger" icon={Square} onClick={() => void job.stop()}>
              {t('common.stop')}
            </Button>
          ) : (
            <Button variant="primary" icon={Swords} busy={job.busy} disabled={!a || !b || !prompt.trim()} onClick={() => void job.start({ prompt: prompt.trim(), sides: [a, b] })}>
              {t('ai.arena.start')}
            </Button>
          )}
        </div>
        {sides.length === 2 && (
          <>
            <div className="grid gap-5 border-t border-line-soft pt-5 lg:grid-cols-2">
              {sides.map((s, i) => (
                <Answer key={i} s={s} name={i ? t('ai.arena.sideB') : t('ai.arena.sideA')} faster={faster === i} />
              ))}
            </div>
            {r?.seed != null && <p className="text-[12.5px] text-mute">{t('ai.arena.seed', { seed: String(r.seed) })}</p>}
          </>
        )}
      </div>
    </Card>
  )
}

const said = (s: Side) => ({ content: s.text, thinking: s.thinking, stats: s.stats, ...(s.error && { error: s.error }) })

function Answer({ s, name, faster }: { s: Side; name: string; faster: boolean }) {
  const { t } = useI18n()
  const end = useFollow<HTMLDivElement>(s.phase !== 'done' && s.phase !== 'failed')
  const facts: [string, string][] = [
    [t('ai.arena.speed'), s.stats.speed === null ? '—' : tokens(s.stats.speed)],
    [t('ai.term.ttft.name'), s.stats.first === null ? '—' : wait(t, s.stats.first)],
    [t('ai.arena.vram'), s.vram === null ? '—' : mem(s.vram)],
    [t('ai.arena.load'), s.load === null ? '—' : wait(t, s.load * 1000)],
  ]
  return (
    <section className="flex min-w-0 flex-col rounded-lg border border-line bg-pill-hover/40 p-4">
      <header className="mb-3 flex items-start justify-between gap-3">
        <div className="min-w-0">
          <div className="text-[12.5px] text-mute">{name}</div>
          <h3 className="truncate font-medium" data-tip={s.name}>
            {s.name}
          </h3>
        </div>
        {faster && <Badge tone="ok">{t('ai.arena.faster')}</Badge>}
        {(s.phase === 'waiting' || s.phase === 'loading') && <Badge>{t(`ai.arena.${s.phase}`)}</Badge>}
        {s.phase === 'failed' && <Badge tone="crit">{t('ai.arena.failed')}</Badge>}
      </header>
      <dl className="mb-4 grid grid-cols-2 gap-x-4 gap-y-3 xl:grid-cols-4">
        {facts.map(([label, value]) => (
          <div key={label} className="min-w-0">
            <dt className="text-[12.5px] text-mute">{label}</dt>
            <dd className="num font-semibold">{value}</dd>
          </div>
        ))}
      </dl>
      <div className="border-t border-line-soft pt-3">
        <div {...end} className="scroll-aside max-h-[428px] min-h-21">
          {s.error && <Note tone="crit">{s.error}</Note>}
          {!s.text && s.thinking && <p className="text-[13px] leading-5 whitespace-pre-wrap text-mute">{s.thinking.trim()}</p>}
          {s.text && <Markdown text={s.text} />}
          {s.phase === 'done' && <Ending x={said(s)} />}
        </div>
      </div>
    </section>
  )
}
