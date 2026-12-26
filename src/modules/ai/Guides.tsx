import { ArrowRight, CircleAlert, CircleCheck, CircleHelp, Copy, ExternalLink, RotateCw } from 'lucide-react'
import { useState, type ReactNode } from 'react'
import { Badge, Button, Card, cn, IconButton, Note, Page, Resolve, Segmented, Select, Table, Td, Th, Toggle, Tr } from '@/components/ui'
import { useI18n, type PlainKey } from '@/i18n'
import { openExternal } from '@/lib/app'
import { copy } from '@/lib/copy'
import { facts, mem, num } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import { go } from '@/lib/nav'
import { createStore, persisted, useStore } from '@/lib/store'
import { primaryGpu, useReading, val } from '@/lib/telemetry'
import type { AiMedia, AiMediaFormat, AiPicked, AiStep, AiTask } from '@/types/ai'
import type { TabId } from '../registry'
import { kilo } from './format'
import { example, TYPICAL, WHERE, type Facts } from './glossary'
import { useRuntime } from './runtimes'
import { Code, Field, FitCell, TERMS, type TermId } from './shared'
import { useLiveRuntimes } from './targets'

const VIEWS = ['choose', 'solve', 'images', 'speech', 'words'] as const
const view = createStore<(typeof VIEWS)[number]>('choose')

export default function GuidesPage() {
  const { t } = useI18n()
  const v = useStore(view)
  return (
    <Page title={t('ai.guides.title')} subtitle={t('ai.guides.subtitle')}>
      <Segmented label={t('ai.guides.title')} className="flex-wrap self-start" value={v} onChange={view.set} options={VIEWS.map((id) => ({ value: id, label: t(`ai.guides.${id}`) }))} />
      {v === 'choose' && <Picker />}
      {v === 'solve' && <Trouble />}
      {v === 'images' && <Images />}
      {v === 'speech' && <Speech />}
      {v === 'words' && <Glossary />}
    </Page>
  )
}

/* ───────────── Which model to choose ───────────── */

const TASKS = ['chat', 'code', 'reasoning', 'vision', 'translation'] as const satisfies readonly AiTask[]
const PRIORITIES = ['speed', 'balance', 'quality'] as const
const APPS = [
  { value: 'alkaline', label: 'alkaline' },
  { value: 'ollama', label: 'Ollama' },
  { value: 'llama', label: 'llama.cpp' },
] as const

interface Wish {
  task: (typeof TASKS)[number]
  priority: (typeof PRIORITIES)[number]
  /** Where the model is going to run. `null` = in the active engine. */
  app: (typeof APPS)[number]['value'] | null
}
const wish = persisted<Wish>('aiPick', { task: 'chat', priority: 'balance', app: null })
const setWish = (patch: Partial<Wish>) => wish.set((w) => ({ ...w, ...patch }))

function Picker() {
  const { t } = useI18n()
  const w = useStore(wish)
  useLiveRuntimes()
  const app = w.app ?? (useRuntime()?.id === 'ollama' ? 'ollama' : 'alkaline')
  const q = useApi('ai.pick', { task: w.task, priority: w.priority })
  return (
    <Card title={t('ai.pick.title')} info={t('ai.pick.about')}>
      <div className="flex flex-wrap gap-x-10 gap-y-4">
        <Field label={t('ai.pick.task')}>
          <Segmented className="flex-wrap" label={t('ai.pick.task')} value={w.task} onChange={(task) => setWish({ task })} options={TASKS.map((value) => ({ value, label: t(`ai.task.${value}`) }))} />
        </Field>
        <Field label={t('ai.pick.priority')}>
          <Segmented label={t('ai.pick.priority')} value={w.priority} onChange={(priority) => setWish({ priority })} options={PRIORITIES.map((value) => ({ value, label: t(`ai.pick.${value}`) }))} />
        </Field>
        <Field label={t('ai.pick.app')}>
          <Segmented label={t('ai.pick.app')} value={app} onChange={(to) => setWish({ app: to })} options={APPS} />
        </Field>
      </div>
      <Resolve q={q}>{(d) => <Suggestions d={d} app={app} />}</Resolve>
    </Card>
  )
}

function Suggestions({ d, app }: { d: AiPicked; app: NonNullable<Wish['app']> }) {
  const { t } = useI18n()
  if (!d.list.length)
    return (
      <div className="mt-5">
        <Note>{t('ai.pick.none', { size: d.needs ? mem(d.needs) : '?' })}</Note>
      </div>
    )
  const n = num(d.enough)
  return (
    <>
      <p className={cn('mt-5 text-[13px]', d.slow ? 'text-warn' : 'text-mute')}>{d.slow ? t('ai.pick.slow', { n }) : t('ai.pick.enough', { n })}</p>
      <ol className="mt-1 divide-y divide-line">
        {d.list.map((s, i) => (
          <li key={s.model.id} className="grid gap-x-8 gap-y-3 py-4 last:pb-0 lg:grid-cols-2">
            <div className="min-w-0">
              <div className="flex items-baseline gap-2">
                <span className="font-medium">{s.model.name}</span>
                <span className="truncate text-[12.5px] text-faint">{facts([i === 0 && t('ai.pick.first'), s.model.license])}</span>
              </div>
              <p className="mt-0.5 text-[13px] text-mute">{s.model.about}</p>
              <div className="num mt-1.5 flex flex-wrap gap-x-4 text-[13px]">
                <FitCell plan={s.plan} />
                <span className="text-mute">{`${s.quant} · ${mem(s.bytes)}`}</span>
                <span className="text-mute">{t('ai.pick.context', { n: kilo(s.model.context) })}</span>
              </div>
            </div>
            {app === 'alkaline' ? (
              <div className="flex min-w-0 flex-col items-start gap-2.5">
                <p className="text-[13px]">{t('ai.pick.download', { quant: s.quant })}</p>
                <Button size="sm" icon={ExternalLink} onClick={() => void openExternal(`https://huggingface.co/${s.model.repo}/tree/main`)}>
                  Hugging Face
                </Button>
              </div>
            ) : (
              <div className="flush-end flex min-w-0 items-center gap-2 self-start">
                <Code className="min-w-0 flex-1">{s[app]}</Code>
                <IconButton icon={Copy} label={t('ai.common.copy')} onClick={() => void copy(s[app], t('ai.common.copied'))} />
              </div>
            )}
          </li>
        ))}
      </ol>
      <p className="mt-4 text-[12.5px] text-mute">{t('ai.pick.note')}</p>
    </>
  )
}

/* ───────────── Problems ───────────── */

const PROBLEMS = ['memory', 'slow', 'garbled', 'stuck'] as const
const STATES = {
  bad: { icon: CircleAlert, color: 'text-warn', label: 'ai.fix.bad' },
  unknown: { icon: CircleHelp, color: 'text-mute', label: 'ai.fix.unknown' },
  ok: { icon: CircleCheck, color: 'text-ok', label: 'ai.fix.ok' },
} as const satisfies Record<AiStep['state'], { icon: typeof CircleCheck; color: string; label: PlainKey }>
const ORDER = Object.keys(STATES) as AiStep['state'][]

function Trouble() {
  const { t } = useI18n()
  const [problem, setProblem] = useState<(typeof PROBLEMS)[number]>('memory')
  const q = useApi('ai.trouble', { problem })
  const count = (s: AiStep['state']) => q.data?.filter((x) => x.state === s).length ?? 0
  const [bad, open] = [count('bad'), count('unknown')]
  return (
    <Card
      title={t('ai.fix.title')}
      subtitle={t('ai.fix.about')}
      action={
        <Button size="sm" icon={RotateCw} busy={q.loading && !!q.data} onClick={() => void q.refresh()}>
          {t('ai.fix.again')}
        </Button>
      }
    >
      <Segmented className="flex-wrap self-start" label={t('ai.fix.which')} value={problem} onChange={setProblem} options={PROBLEMS.map((value) => ({ value, label: t(`ai.fix.${value}`) }))} />
      <p className="mt-2.5 text-[13px] text-mute">{t(`ai.fix.${problem}About`)}</p>
      <Resolve q={q}>
        {(steps) => (
          <>
            <div className="mt-4 flex flex-wrap items-center gap-2">
              <Badge tone={bad ? 'warn' : 'ok'}>{bad ? t('ai.fix.found', { count: bad }) : t('ai.fix.clean')}</Badge>
              {open > 0 && <Badge>{t('ai.fix.open', { count: open })}</Badge>}
            </div>
            <ol className="mt-2 divide-y divide-line">
              {[...steps]
                .sort((a, b) => ORDER.indexOf(a.state) - ORDER.indexOf(b.state))
                .map((s) => (
                  <Step key={s.title} s={s} />
                ))}
            </ol>
            {!bad && <p className="mt-3 text-[13px] text-mute">{t(`ai.fix.${problem}Else`)}</p>}
          </>
        )}
      </Resolve>
    </Card>
  )
}

function Step({ s }: { s: AiStep }) {
  const { t } = useI18n()
  const { icon: Icon, color, label } = STATES[s.state]
  // The place where it's solved can be another card of this screen.
  const tab = s.tab && s.tab !== 'ai.guides' ? (s.tab as TabId) : null
  return (
    <li className="flush-end flex items-start gap-3 py-3">
      <Icon className={cn('mt-0.5 size-4 shrink-0', color)} role="img" aria-label={t(label)} />
      <div className="min-w-0 flex-1">
        <div className="font-medium">{s.title}</div>
        <p className="mt-0.5 text-[13px] text-mute">{s.text}</p>
      </div>
      {tab && (
        <Button size="sm" variant={s.state === 'bad' ? 'secondary' : 'ghost'} onClick={() => go(tab)}>
          {t(`nav.${tab}.title`)}
        </Button>
      )}
    </li>
  )
}

/* ───────────── Images and audio ───────────── */

const SIZES = ['512x512', '768x768', '1024x1024', '1280x720', '1536x1024', '1920x1080', '2048x2048'] as const
/** The formats of every model, from the most faithful to the smallest. "Q4_K_M" and "Q4_K_S" share a column. */
const FORMATS = ['FP16', 'Q8', 'FP8', 'Q6', 'Q5', 'NF4', 'Q4'] as const
const column = (f: AiMediaFormat) => f.id.split('_')[0]!

const picture = persisted('aiPicture', { size: '1024x1024' as (typeof SIZES)[number], control: false, loras: 0 })

function Images() {
  const { t } = useI18n()
  const p = useStore(picture)
  const set = (patch: Partial<typeof p>) => picture.set((s) => ({ ...s, ...patch }))
  const [width = 1024, height = 1024] = p.size.split('x').map(Number)
  const q = useApi('ai.media', { width, height, control: p.control, loras: p.loras })
  const m = q.data
  return (
    <Card title={t('ai.media.title')} subtitle={m && (m.gpu ? t('ai.media.about', { gpu: m.gpu, vram: mem(m.vram) }) : t('ai.media.noGpu'))}>
      <div className="mb-4 flex flex-wrap items-end gap-x-8 gap-y-4">
        <Field label={t('ai.media.size')}>
          <Select label={t('ai.media.size')} value={p.size} onChange={(size) => set({ size })} options={SIZES.map((value) => ({ value, label: value.replace('x', ' × ') }))} />
        </Field>
        <Field label={<Tip text={t('ai.media.lorasTip')}>{t('ai.media.loras')}</Tip>}>
          <Segmented label={t('ai.media.loras')} value={p.loras} onChange={(loras) => set({ loras })} options={[0, 1, 2, 3, 4].map((value) => ({ value, label: num(value) }))} />
        </Field>
        <Field label={<Tip text={t('ai.media.controlTip')}>{t('ai.media.control')}</Tip>}>
          <div className="flex h-9 items-center">
            <Toggle label={t('ai.media.control')} checked={p.control} onChange={(control) => set({ control })} />
          </div>
        </Field>
      </div>
      <Resolve q={q}>
        {(d) => (
          <Table>
            <thead>
              <tr>
                <Th>{t('ai.matrix.model')}</Th>
                {FORMATS.map((f) => (
                  <Th key={f} right className="px-1.5">
                    {f}
                  </Th>
                ))}
                <Th right>{t('ai.media.time')}</Th>
              </tr>
            </thead>
            <tbody>
              {d.images.map((x) => {
                const best = x.formats.find((f) => f.id === x.best)
                const extra = facts([p.control && !x.control && t('ai.media.noControl'), t('ai.media.steps', { count: x.steps }), !x.commercial && t('ai.media.personal')])
                return (
                  <Tr key={x.id}>
                    <Td className="w-full max-w-0 min-w-36">
                      <Tip text={[t('ai.media.moments', { encoder: mem(x.encoder), decode: mem(x.decode) }), x.tiled && t('ai.media.tiled')].filter(Boolean).join(' ')}>{x.name}</Tip>
                      <span className="block truncate text-[12.5px] text-mute" data-tip={extra}>
                        {extra}
                      </span>
                    </Td>
                    {FORMATS.map((id) => (
                      <Td key={id} right className="px-1.5">
                        <Room f={x.formats.find((f) => column(f) === id)} best={x.best} inGb />
                      </Td>
                    ))}
                    <Td right>
                      {best?.seconds ? (
                        <span data-tip={t('ai.media.estimate', { format: best.id })} tabIndex={0}>
                          {span(best.seconds)}
                        </span>
                      ) : (
                        <span className="text-mute" data-tip={t('ai.media.noTime')} tabIndex={0}>
                          —
                        </span>
                      )}
                    </Td>
                  </Tr>
                )
              })}
            </tbody>
          </Table>
        )}
      </Resolve>
      <p className="mt-3 text-[12.5px] text-mute">{t('ai.media.formats')}</p>
    </Card>
  )
}

/** "15–29 s", or "2–4 min". */
const span = ([low, high]: readonly [number, number]) => {
  const digits = (v: number) => (v < 10 ? 1 : 0)
  if (high < 120) return `${num(low, digits(low), 0)}–${num(high, digits(high), 0)} s`
  return `${num(low / 60, digits(low / 60), 0)}–${num(high / 60, digits(high / 60), 0)} min`
}

function Tip({ text, children }: { text: string; children: ReactNode }) {
  return (
    <span data-tip={text} tabIndex={0} className="underline decoration-faint decoration-dotted underline-offset-[3px]">
      {children}
    </span>
  )
}

/** Memory of one format, dimmer as it moves away from the card. The best one for this PC stands out. `inGb` = the table already
 * says the unit. */
function Room({ f, best, inGb }: { f: AiMediaFormat | undefined; best: string | null; inGb?: boolean }) {
  const { t } = useI18n()
  if (!f) return <span className="text-faint">—</span>
  const says = { gpu: t('ai.media.fits'), split: t('ai.media.part', { size: mem(f.outside) }), ram: t('ai.media.onCpu'), no: t('ai.media.above') }[f.fit]
  return (
    <span className="inline-flex items-center gap-1.5 whitespace-nowrap" data-tip={`${f.id}: ${says} ${t('ai.media.parts', { file: mem(f.bytes) })}`} tabIndex={0}>
      <span className={cn('num', f.id === best ? 'font-semibold' : f.fit === 'gpu' ? '' : f.fit === 'no' ? 'text-faint line-through' : 'text-mute')}>{inGb ? num(f.total / 1024 ** 3, 1) : mem(f.total)}</span>
    </span>
  )
}

function Speech() {
  const { t } = useI18n()
  const q = useApi('ai.media')
  const minutes = ([low, high]: readonly [number, number]) => (high < 1 ? t('ai.audio.under', { n: 1 }) : t('ai.audio.minutes', { low: num(low, low < 10 ? 1 : 0, 0), high: num(high, high < 10 ? 1 : 0, 0) }))
  const columns = ['FP16', 'Q8', 'Q5'] as const
  return (
    <Card title={t('ai.audio.title')} info={t('ai.audio.about')}>
      <Resolve q={q}>
        {(d: AiMedia) => (
          <Table>
            <thead>
              <tr>
                <Th>{t('ai.matrix.model')}</Th>
                {columns.map((f) => (
                  <Th key={f} right>
                    {f}
                  </Th>
                ))}
                {d.gpu && <Th right>{t('ai.audio.card')}</Th>}
                <Th right>{t('ai.audio.cpu')}</Th>
              </tr>
            </thead>
            <tbody>
              {d.audio.map((x) => (
                <Tr key={x.id}>
                  <Td className="w-full">{x.name}</Td>
                  {columns.map((id) => (
                    <Td key={id} right>
                      <Room f={x.formats.find((f) => column(f) === id)} best={x.best} />
                    </Td>
                  ))}
                  {d.gpu && <Td right>{x.gpu ? minutes(x.gpu) : '—'}</Td>}
                  <Td right>{minutes(x.cpu)}</Td>
                </Tr>
              ))}
            </tbody>
          </Table>
        )}
      </Resolve>
      <p className="mt-3 text-[12.5px] text-mute">{t('ai.audio.note')}</p>
    </Card>
  )
}

/* ───────────── Glossary ───────────── */

function useFacts(): Partial<Facts> {
  const hardware = useApi('ai.hardware').data
  const answer = useApi('ai.calc', TYPICAL).data
  const slow = useApi('ai.calc', { ...TYPICAL, flash: false }).data
  const large = useApi('ai.calc', { ...TYPICAL, batch: 2048 }).data
  const matrix = useApi('ai.matrix').data
  const runs = useApi('ai.runs').data
  // Only what was already found: the guide doesn't start a search on the drives.
  const files = useApi('ai.scan').data?.items
  const g = useReading(primaryGpu)
  const [used, total, shared] = [val(g?.vramUsed), val(g?.vramTotal), val(g?.vramShared)]
  const card = used !== null && total !== null && !g?.integrated ? { used, total, shared: shared ?? 0 } : undefined
  return { ...(hardware && { hardware }), ...(answer && { answer }), ...(slow && { slow }), ...(large && { large }), ...(matrix && { matrix }), ...(runs && { runs }), ...(files && { files }), ...(card && { card }) }
}

function Glossary() {
  const { t } = useI18n()
  const facts = useFacts()
  return (
    <Card title={t('ai.words.title')} info={t('ai.words.about')}>
      <dl className="grid gap-x-10 lg:grid-cols-2">
        {TERMS.map((k) => (
          <Word key={k} k={k} here={example(t, k, facts)} />
        ))}
      </dl>
    </Card>
  )
}

function Word({ k, here }: { k: TermId; here: string | null }) {
  const { t } = useI18n()
  const tab = WHERE[k] as TabId
  const place = t(`nav.${tab}.title`)
  return (
    <div className="border-t border-line py-3.5">
      <dt className="flex items-center justify-between gap-3">
        <span className="font-semibold">{t(`ai.term.${k}.name`)}</span>
        <button type="button" onClick={() => go(tab)} className="inline-flex shrink-0 items-center gap-1 text-[12.5px] text-mute transition-colors hover:text-ink">
          {place}
          <ArrowRight className="size-3.5" aria-hidden />
        </button>
      </dt>
      <dd className="mt-1 text-[13px]">
        {t(`ai.term.${k}.text`)}
        {here && (
          <span className="mt-1 block text-balance text-mute">
            <span className="font-medium text-ink">{`${t('ai.words.here')}: `}</span>
            {here}
          </span>
        )}
      </dd>
    </div>
  )
}
