import { Copy, Gauge } from 'lucide-react'
import { useState } from 'react'
import { Button, Card, cn, Fold, Folds, IconButton, KV, Note, Page, Resolve, Segmented, Select, Slider, Stat, Stats, Table, Td, Th, Toggle, Tr } from '@/components/ui'
import { useI18n } from '@/i18n'
import { copy } from '@/lib/copy'
import { fail } from '@/lib/fail'
import { facts, mem, num, pct, rate } from '@/lib/format'
import { api, useApi, type Query } from '@/lib/ipc'
import { persisted, useStore } from '@/lib/store'
import type { AiAnswer, AiAxis, AiCache, AiGpu, AiHardware, AiMedia, AiPick, AiRow, Range, Speed } from '@/types/ai'
import { kilo, million, seconds, speedText } from './format'
import { needText, PARTS, segments, speedOf } from './needs'
import { AiTerm, Field, FitBadge, FitCell, ModelSelect, Params } from './shared'

export default function ReadinessPage() {
  const { t } = useI18n()
  // The free memory changes with every program that opens or closes.
  const hw = useApi('ai.hardware', undefined, { every: 4000 })
  return (
    <Page title={t('ai.ready.title')} subtitle={t('ai.ready.subtitle')}>
      <Resolve q={hw} loading={t('ai.ready.reading')}>
        {(h) => (
          <>
            {/* Side by side only where the longest name of a model fits. */}
            <div className="grid gap-5 min-[1340px]:grid-cols-[minmax(0,1fr)_minmax(0,1.6fr)]">
              <Score h={h} />
              <Matrix usable={h.usable} />
            </div>
            <Folds>
              <Fold id="calc" title={t('ai.calc.title')} hint={t('ai.calc.hint')} many>
                <Calculator refresh={hw.refresh} />
              </Fold>
              <Fold id="cards" title={t('ai.multi.title')} hint={main(h)?.name ?? t('ai.ready.noCard')}>
                <Cards h={h} />
              </Fold>
              <Fold id="upgrade" title={t('ai.upgrade.title')} hint={t('ai.upgrade.hint')}>
                <Upgrade h={h} />
              </Fold>
            </Folds>
          </>
        )}
      </Resolve>
    </Page>
  )
}

/** Instructions that llama.cpp uses, the most important first. */
const USEFUL = ['AVX-512', 'VNNI', 'AVX2', 'FMA3', 'F16C']

const main = (h: AiHardware): AiGpu | undefined => h.gpus.filter((g) => g.speed && !g.integrated).sort((a, b) => b.total - a.total)[0]

function Score({ h }: { h: AiHardware }) {
  const { t } = useI18n()
  const g = main(h)
  const source = (s: Speed) => t(`ai.source.${s.source}`)
  const speed = g?.speed ?? h.ram.speed
  const useful = USEFUL.filter((f) => h.cpu.features.includes(f))
  // Every driver of NVIDIA brings CUDA. Which version of it, only a card that is awake says.
  const engines = facts([g?.vendor === 'nvidia' && 'CUDA', h.vulkan && `Vulkan ${h.vulkan.split('.').slice(0, 2).join('.')}`])
  const values: Record<AiAxis, { value: string; tip?: string }> = {
    vram: { value: g ? mem(g.total) : t('ai.ready.noCard') },
    bandwidth: speed ? { value: speedOf(t, speed), tip: source(speed) } : { value: t('common.notReported') },
    ram: { value: t('ai.ready.ramFree', { free: mem(h.ram.free), total: mem(h.ram.total) }) },
    acceleration: { value: engines || t('ai.ready.onlyCpu'), ...(g?.compute && { tip: t('ai.ready.compute', { version: g.compute.join('.') }) }) },
    instructions: { value: facts(useful.slice(0, 3)) || t('ai.ready.none'), tip: facts(useful) },
    storage: h.drive?.speed ? { value: t('ai.speed.measured', { speed: rate(h.drive.speed.value * 1e6) }), tip: source(h.drive.speed) } : { value: t('ai.ready.notMeasured') },
  }
  return (
    <Card title={t('ai.ready.score')} info={t('ai.ready.scoreAbout')}>
      <div className="flex items-baseline gap-2">
        <span className="num text-[34px] leading-10 font-semibold tracking-[-0.02em]">{num(h.score.total)}</span>
        <span className="text-[13px] text-mute">{t('ai.ready.of100')}</span>
      </div>
      <p className="mb-3" data-tip={t(`ai.tier.${h.score.tier}About`)}>
        {t(`ai.tier.${h.score.tier}`)}
      </p>
      <dl>
        {h.score.axes.map((a) => (
          <div key={a.axis} data-tip={[t(`ai.axis.${a.axis}About`), values[a.axis].tip].filter(Boolean).join(' ')} tabIndex={0} className="flex h-10 items-center justify-between gap-6 border-b border-line-soft text-[13.5px] last:border-0">
            <dt className="shrink-0 text-mute">{t(`ai.axis.${a.axis}`)}</dt>
            <dd className="num min-w-0 truncate text-right">{values[a.axis].value}</dd>
          </div>
        ))}
      </dl>
    </Card>
  )
}

/** Every graphics card and how to divide a model between them. */
function Cards({ h }: { h: AiHardware }) {
  const { t } = useI18n()
  const split = h.split?.map((v) => num(v, 2, 0).replace(',', '.')).join(',')
  return (
    <Card title={t('ai.multi.title')} subtitle={t('ai.multi.about')}>
      <ul className="flex flex-col divide-y divide-line-soft">
        {h.gpus.map((g) => (
          <li key={g.id} className="py-2.5 first:pt-0">
            <div className="flex items-baseline justify-between gap-4">
              <span className="truncate font-medium">{g.name}</span>
              <span className="shrink-0 text-[12.5px] text-mute">{g.integrated ? t('ai.multi.integrated') : t('ai.multi.dedicated')}</span>
            </div>
            <div className="num mt-0.5 flex flex-wrap gap-x-4 text-[13px] text-mute">
              <span>{g.free === null ? mem(g.total) : t('ai.ready.ramFree', { free: mem(g.free), total: mem(g.total) })}</span>
              {g.speed && (
                <span data-tip={t(`ai.source.${g.speed.source}`)} tabIndex={0}>
                  {speedOf(t, g.speed)}
                </span>
              )}
              {g.link && g.link[3] > 0 && <span data-tip={t('ai.multi.linkTip', { gen: g.link[2], lanes: g.link[3] })}>{`PCIe ${g.link[0] || g.link[2]}.0 ×${g.link[1] || g.link[3]}`}</span>}
              {g.asleep && <span>{t('ai.multi.asleep')}</span>}
            </div>
          </li>
        ))}
      </ul>
      {split && (
        <div className="mt-3 flex items-center gap-2 rounded-lg border border-line bg-track py-1 pr-1 pl-3 font-mono text-[12.5px]">
          <span className="selectable min-w-0 flex-1 truncate">{`--tensor-split ${split}`}</span>
          <IconButton icon={Copy} label={t('ai.common.copy')} onClick={() => void copy(`--tensor-split ${split}`, t('ai.common.copied'))} />
        </div>
      )}
      <ul className="mt-3 flex flex-col gap-2 text-[13px] text-mute">
        {h.notes.map((n) => (
          <li key={n}>{n}</li>
        ))}
      </ul>
    </Card>
  )
}

/** What this PC runs, by size of model. */
function Matrix({ usable }: { usable: number | null }) {
  const { t } = useI18n()
  const [kind, setKind] = useState<'text' | 'media'>('text')
  const q = useApi('ai.matrix')
  const media = useApi('ai.media', undefined, { enabled: kind === 'media' })
  const [all, setAll] = useState(false)
  return (
    <Card
      title={t('ai.matrix.title')}
      info={kind === 'text' ? t('ai.matrix.about') : t('ai.matrix.aboutMedia')}
      action={
        <Segmented
          label={t('ai.matrix.kind')}
          value={kind}
          onChange={setKind}
          options={[
            { value: 'text', label: t('ai.matrix.text') },
            { value: 'media', label: t('ai.matrix.media') },
          ]}
        />
      }
    >
      {kind === 'text' ? <Languages q={q} all={all} usable={usable} /> : <Resolve q={media}>{(m) => <Media m={m} />}</Resolve>}
      {kind === 'text' && (q.data?.length ?? 0) > FEW && (
        <div className="mt-3 flex items-baseline justify-between gap-4 text-[13px] text-mute">
          <button type="button" className="hover:text-ink" aria-expanded={all} onClick={() => setAll(!all)}>
            {all ? t('ai.common.less') : t('ai.common.all', { n: q.data!.length })}
          </button>
          <span className="truncate">{t('ai.matrix.note')}</span>
        </div>
      )}
    </Card>
  )
}

/** Enough to know what this PC can do. */
const FEW = 7

function Languages({ q, all, usable }: { q: Query<AiRow[]>; all: boolean; usable: number | null }) {
  const { t } = useI18n()
  return (
    <Resolve q={q}>
      {(rows) => (
        <Table>
          <thead>
            <tr>
              <Th>{t('ai.matrix.model')}</Th>
              <Th right>{t('ai.matrix.size')}</Th>
              <Th>{t('ai.matrix.compact')}</Th>
              <Th>{t('ai.matrix.precise')}</Th>
            </tr>
          </thead>
          <tbody>
            {(all ? rows : rows.slice(0, FEW)).map((r) => (
              <Tr key={r.id}>
                <Td grow>{r.name}</Td>
                <Td right className="text-mute">
                  <Params billions={r.billions} active={r.active} />
                </Td>
                {[0, 1].map((i) => {
                  const c = r.cells[i]
                  return <Td key={i}>{c ? <FitCell plan={c.plan} tip={needText(t, c, usable, r.summary)} /> : <span className="text-faint">—</span>}</Td>
                })}
              </Tr>
            ))}
          </tbody>
        </Table>
      )}
    </Resolve>
  )
}

/** Models that draw and that listen, in the best format for this PC. */
function Media({ m }: { m: AiMedia }) {
  const { t } = useI18n()
  const rows = [...m.images.map((x) => ({ ...x, kind: t('ai.matrix.image') })), ...m.audio.map((x) => ({ ...x, kind: t('ai.matrix.audio') }))]
  return (
    <Table>
      <thead>
        <tr>
          <Th>{t('ai.matrix.model')}</Th>
          <Th>{t('ai.matrix.kind')}</Th>
          <Th>{t('ai.quants.format')}</Th>
          <Th right>{t('ai.quants.total')}</Th>
          <Th>{t('ai.quants.runs')}</Th>
        </tr>
      </thead>
      <tbody>
        {rows.map((r) => {
          const f = r.formats.find((x) => x.id === r.best) ?? r.formats.at(-1)
          return (
            <Tr key={r.id}>
              <Td>{r.name}</Td>
              <Td className="text-mute">{r.kind}</Td>
              <Td className="text-mute">{f?.id}</Td>
              <Td right>{f ? mem(f.total) : '—'}</Td>
              <Td>
                <FitCell plan={{ fit: f?.fit ?? 'no', tokens: null }} />
              </Td>
            </Tr>
          )
        })}
      </tbody>
    </Table>
  )
}

const CONTEXTS = [2048, 4096, 8192, 16384, 32768, 65536, 131072]
const SIZES = [0.5, 1, 1.7, 3, 4, 7, 8, 12, 14, 20, 24, 27, 32, 70, 120, 235, 405]

interface Calc {
  kind: AiPick['kind']
  billions: number
  known: string
  file: string | null
  quant: string
  /** Of the chosen file. `null` = its own. */
  fileQuant: string | null
  context: number
  batch: number
  cache: AiCache
  flash: boolean
}

const calc = persisted<Calc>('ai-calc', { kind: 'known', billions: 8, known: 'llama-3.1-8b', file: null, quant: 'Q4_K_M', fileQuant: null, context: 8192, batch: 512, cache: 'f16', flash: true })
const setCalc = (patch: Partial<Calc>) => calc.set((c) => ({ ...c, ...patch }))
const setQuant = (quant: string) => setCalc(calc.get().kind === 'file' ? { fileQuant: quant } : { quant })

function pickOf(c: Calc): AiPick | null {
  if (c.kind === 'size') return { kind: 'size', billions: c.billions }
  if (c.kind === 'known') return { kind: 'known', id: c.known }
  return c.file ? { kind: 'file', path: c.file } : null
}

/** Memory, formats, layers and first load of one model. */
function Calculator({ refresh }: { refresh: () => Promise<void> }) {
  const { t } = useI18n()
  const c = useStore(calc)
  const pick = pickOf(c)
  const quant = c.kind === 'file' ? c.fileQuant : c.quant
  const q = useApi('ai.calc', { pick: pick ?? { kind: 'size', billions: c.billions }, quant, context: c.context, batch: c.batch, cache: c.cache, flash: c.flash }, { enabled: pick !== null, every: 8000 })
  // Next to an error, the last answer would be about another model.
  const a = pick && !q.error ? q.data : undefined
  return (
    <>
      <Card subtitle={t('ai.calc.about')}>
        <div className="grid gap-x-10 gap-y-6 lg:grid-cols-[320px_minmax(0,1fr)]">
          <Inputs c={c} a={a} />
          <div className="flex min-w-0 flex-col">
            {pick && q.error ? <Note tone="crit">{q.error.message}</Note> : a ? <Needs a={a} /> : <p className="py-10 text-center text-[13.5px] text-mute">{t('ai.calc.choose')}</p>}
          </div>
        </div>
      </Card>
      {a && (
        // The widest line of the formats needs 510 px.
        <div className="grid items-start gap-x-10 gap-y-7 xl:grid-cols-[minmax(520px,1.15fr)_minmax(0,1fr)]">
          <Formats a={a} />
          <div className="flex min-w-0 flex-col gap-7">
            <Layers a={a} />
            <Load a={a} file={c.kind === 'file' ? c.file : null} after={async () => void (await Promise.all([q.refresh(), refresh()]))} />
          </div>
        </div>
      )}
    </>
  )
}

function Inputs({ c, a }: { c: Calc; a: AiAnswer | undefined }) {
  const { t } = useI18n()
  const catalog = useApi('ai.catalog', undefined, { enabled: c.kind === 'known' })
  const own = c.kind === 'file'
  // The file has its real size only in its own format: the others are estimates for the same model.
  const quants = a?.quants.map((x) => ({ value: x.id, label: own && x.exact ? t('ai.quants.own', { name: x.id }) : x.id })) ?? [{ value: c.quant, label: c.quant }]
  const quant = own && a ? a.quant : c.quant
  return (
    <div className="flex flex-col gap-4">
      <Field label={t('ai.calc.model')}>
        <Segmented
          label={t('ai.calc.model')}
          value={c.kind}
          onChange={(kind) => setCalc({ kind })}
          options={[
            { value: 'known', label: t('ai.calc.known') },
            { value: 'file', label: t('ai.calc.mine') },
            { value: 'size', label: t('ai.calc.bySize') },
          ]}
        />
        <div className="mt-2">
          {c.kind === 'known' && (
            <Select label={t('ai.calc.known')} className="w-full" value={c.known} onChange={(known) => setCalc({ known })} options={(catalog.data ?? [{ id: c.known, name: '…' }]).map((m) => ({ value: m.id, label: m.name }))} />
          )}
          {c.kind === 'file' && <ModelSelect label={t('ai.calc.mine')} value={c.file} onChange={(file) => setCalc({ file, fileQuant: null })} />}
          {c.kind === 'size' && (
            <div className="flex items-center gap-3">
              <Slider label={t('ai.calc.bySize')} min={0} max={SIZES.length - 1} value={Math.max(0, SIZES.indexOf(c.billions))} onChange={(i) => setCalc({ billions: SIZES[i] ?? 8 })} />
              <span className="num w-14 text-right">{`${num(c.billions, 1, 0)} B`}</span>
            </div>
          )}
        </div>
      </Field>
      {(!own || a) && (
        <Field label={<AiTerm k="quant" />}>
          {/* Another model may not have the format chosen before. */}
          <Select label={t('ai.term.quant.name')} className="w-full" value={quants.some((q) => q.value === quant) ? quant : quants[0]!.value} onChange={setQuant} options={quants} />
        </Field>
      )}
      <Field label={<AiTerm k="context" />}>
        <div className="flex items-center gap-3">
          <Slider label={t('ai.term.context.name')} min={0} max={CONTEXTS.length - 1} value={Math.max(0, CONTEXTS.indexOf(c.context))} onChange={(i) => setCalc({ context: CONTEXTS[i] ?? 8192 })} />
          <span className="num w-14 text-right">{kilo(c.context)}</span>
        </div>
      </Field>
      <Field label={<AiTerm k="batch" />}>
        <Segmented label={t('ai.term.batch.name')} value={c.batch} onChange={(batch) => setCalc({ batch })} options={[128, 512, 1024, 2048].map((v) => ({ value: v, label: String(v) }))} />
      </Field>
      <div className="flex items-center justify-between gap-4">
        <AiTerm k="flash" />
        <Toggle label={t('ai.term.flash.name')} checked={c.flash} onChange={(flash) => setCalc({ flash, ...(!flash && { cache: 'f16' }) })} />
      </div>
      <Field label={<AiTerm k="kv" />}>
        <Segmented
          label={t('ai.term.kv.name')}
          value={c.cache}
          onChange={(cache) => setCalc({ cache })}
          options={[
            { value: 'f16', label: 'FP16' },
            { value: 'q8', label: 'Q8_0', disabled: !c.flash, tip: t('ai.calc.cacheTip') },
            { value: 'q4', label: 'Q4_0', disabled: !c.flash, tip: t('ai.calc.cacheTip') },
          ]}
        />
      </Field>
    </div>
  )
}

/**
 * A line across the bar with its label. The label leans to the middle as the line gets closer to an end, so it always
 * touches the line and never leaves the bar, with any model and any card.
 */
function Mark({ at, label, below }: { at: number; label: string; below: boolean }) {
  const x = Math.min(1, Math.max(0, at)) * 100
  return (
    <>
      <span className={cn('absolute w-px bg-ink/70', below ? '-bottom-1.5 top-0' : '-top-1.5 bottom-0')} style={{ left: `${x}%` }} aria-hidden />
      <span className={cn('num absolute inset-x-0 flex text-[12px] text-mute', below ? 'top-full mt-2' : 'bottom-full mb-2')}>
        <span style={{ flex: `${x} 1 0` }} />
        <span className="min-w-0 truncate">{label}</span>
        <span style={{ flex: `${100 - x} 1 0` }} />
      </span>
    </>
  )
}

/** From this size, the part of the model that stays in the RAM is worth a sentence. */
const TABLE = 100 * 1024 ** 2

/** Weights, conversation, working memory and driver, against the card. */
function Needs({ a }: { a: AiAnswer }) {
  const { t } = useI18n()
  const card = a.vramTotal > 0
  const [total, free] = card ? [a.vramTotal, a.vramFree] : [a.ramTotal, a.ramFree]
  const scale = Math.max(a.need.total, total) * 1.02
  const file = t(a.exact ? 'ai.calc.exactFile' : 'ai.calc.guessFile', { size: mem(a.bytes) })
  return (
    <div className="@container">
      {/* Side by side or one below the other by the width of the column, and not by the one of the numbers. */}
      <div className="flex flex-col gap-3 @[480px]:flex-row @[480px]:items-end @[480px]:justify-between @[480px]:gap-6">
        <Stat size="lg" label={t('ai.calc.needs', { name: a.name })} value={mem(a.need.total)} hint={file} />
        <div className="flex flex-wrap items-center gap-x-2.5 gap-y-1.5 @[480px]:flex-col @[480px]:items-end">
          <FitBadge fit={a.clean.fit} />
          {a.clean.tokens && <span className="num text-[13px] text-mute">{t('ai.common.about', { speed: speedText(a.clean.tokens) })}</span>}
        </div>
      </div>
      <div className="relative mt-9 mb-8 h-7">
        <div className="flex h-full overflow-hidden rounded-md border border-line bg-track" role="img" aria-label={t('ai.calc.bar', { need: mem(a.need.total), total: mem(total) })}>
          {segments(a.need).map((p) => (
            <span
              key={p.id}
              className={cn('h-full border-r border-canvas last:border-0', p.id === 'lookup' && 'opacity-40')}
              style={{ width: `${(p.bytes / scale) * 100}%`, background: `var(--${p.color})` }}
              data-tip={`${t(`ai.need.${p.id}`)}: ${mem(p.bytes)}`}
            />
          ))}
        </div>
        <Mark at={total / scale} label={t(card ? 'ai.calc.cardTotal' : 'ai.calc.ramTotal', { size: mem(total) })} below={false} />
        {free < total * 0.98 && <Mark at={free / scale} label={t('ai.calc.freeNow', { size: mem(free) })} below />}
      </div>
      <dl className="grid gap-x-8 xl:grid-cols-2">
        {PARTS.map((p) => (
          <div key={p.id} className="flex items-baseline gap-2.5 border-b border-line-soft py-1.5 text-[13px]">
            <span className="size-2.5 shrink-0 translate-y-px rounded-[3px]" style={{ background: `var(--${p.color})` }} aria-hidden />
            <dt className="min-w-0 flex-1 truncate text-mute" data-tip={t(`ai.need.${p.id}About`)}>
              {t(`ai.need.${p.id}`)}
            </dt>
            <dd className="num">{mem(a.need[p.id])}</dd>
          </div>
        ))}
      </dl>
      <p className="mt-4 text-[13px] text-mute">
        {[
          card && (a.longest ? t('ai.calc.longest', { n: kilo(a.longest) }) : t('ai.calc.tooBig')),
          a.model.context > 0 && t('ai.calc.trained', { n: kilo(a.model.context) }),
          card && a.need.lookup > TABLE && t('ai.calc.table', { card: mem(a.need.card), ram: mem(a.need.lookup) }),
          a.model.active > 0 && t('ai.calc.active', { active: million(a.model.active), total: million(a.model.params) }),
          card && a.open > 0 && t('ai.calc.open', { size: mem(a.open) }),
        ]
          .filter(Boolean)
          .join(' ')}
      </p>
    </div>
  )
}

/** The same model in every format, side by side. */
function Formats({ a }: { a: AiAnswer }) {
  const { t } = useI18n()
  return (
    <Card title={t('ai.quants.title')} subtitle={t('ai.quants.about')}>
      <Table>
        <thead>
          <tr>
            <Th>{t('ai.quants.format')}</Th>
            <Th right>{t('ai.quants.file')}</Th>
            <Th right>{t('ai.quants.total')}</Th>
            <Th>{t('ai.quants.runs')}</Th>
            <Th right>{t('ai.quants.loss')}</Th>
          </tr>
        </thead>
        <tbody>
          {a.quants.map((q) => (
            <Tr key={q.id} selected={q.id === a.quant} onClick={() => setQuant(q.id)} className="cursor-pointer">
              <Td className="font-medium">
                <button type="button" onClick={() => setQuant(q.id)}>
                  {q.id}
                </button>
              </Td>
              <Td right data-tip={q.exact ? t('ai.calc.exact') : t('ai.calc.guess')}>
                {q.exact ? '' : '≈ '}
                {mem(q.bytes)}
              </Td>
              <Td right>{mem(q.total)}</Td>
              <Td>
                <FitCell plan={q.plan} />
              </Td>
              <Td right>{q.loss === null ? <span className="text-faint">—</span> : q.loss < 0.0001 ? t('ai.quants.noLoss') : `+${num(q.loss, q.loss < 0.1 ? 3 : 2)}`}</Td>
            </Tr>
          ))}
        </tbody>
      </Table>
      <p className="mt-3 text-[12.5px] text-mute">{t(a.model.native ? 'ai.quants.native' : 'ai.quants.note')}</p>
    </Card>
  )
}

/** How many layers fit on the card at this moment, and what each one gives. */
function Layers({ a }: { a: AiAnswer }) {
  const { t } = useI18n()
  const [chosen, setChosen] = useState<number | null>(null)
  const layers = a.now.layers
  const top = Math.max(1, ...a.curve.map((s) => s.tokens?.[1] ?? 0))
  const about = (r: Range | null) => (r ? t('ai.common.about', { speed: speedText(r) }) : t('ai.layers.unknown'))
  const n = Math.min(chosen ?? a.now.onGpu, a.curve.length - 1)
  const at = a.curve[n]
  return (
    <Card title={<AiTerm k="offload">{t('ai.layers.title')}</AiTerm>} subtitle={t('ai.layers.about')}>
      {!at ? (
        <p className="text-[13px] text-mute">{t('ai.layers.noCard')}</p>
      ) : (
        <>
          <Stats className="grid-cols-2">
            <Stat label={t('ai.layers.now')} value={t('ai.layers.of', { n: a.now.onGpu, total: layers })} hint={a.now.fit === 'no' ? t('ai.fit.no') : about(a.now.tokens)} />
            <Stat label={t('ai.layers.clean')} value={t('ai.layers.of', { n: a.clean.onGpu, total: layers })} hint={a.clean.fit === 'no' ? t('ai.fit.no') : about(a.clean.tokens)} />
          </Stats>
          <div className="mt-5 flex h-20 items-end gap-px" aria-hidden>
            {a.curve.map((s, i) => (
              <span key={s.layers} className={cn('min-w-0 flex-1 rounded-t-[2px]', i === n ? 'bg-ink' : i <= a.now.onGpu ? 'bg-fill' : 'bg-pill')} style={{ height: `${Math.max(3, ((s.tokens?.[1] ?? 0) / top) * 100)}%` }} />
            ))}
          </div>
          <div className="mt-2">
            <Slider label={t('ai.layers.title')} min={0} max={a.curve.length - 1} value={n} onChange={setChosen} />
          </div>
          <div className="num mt-3 flex flex-wrap items-center justify-between gap-3 text-[13px]">
            <span className="font-mono text-[12.5px]">{`--n-gpu-layers ${at.layers}`}</span>
            <span className="text-mute">{t('ai.layers.uses', { size: mem(at.vram) })}</span>
            <span>{about(at.tokens)}</span>
          </div>
          {a.now.cpuMoe > 0 && <p className="mt-3 text-[13px] text-mute">{t('ai.layers.moe', { n: a.now.cpuMoe })}</p>}
          {n > a.now.onGpu && <p className="mt-3 text-[13px] text-warn">{t('ai.layers.over')}</p>}
        </>
      )}
    </Card>
  )
}

/** Time until the model answers for the first time. */
function Load({ a, file, after }: { a: AiAnswer; file: string | null; after: () => Promise<void> }) {
  const { t } = useI18n()
  const [busy, setBusy] = useState(false)
  const l = a.load
  const measure = async () => {
    setBusy(true)
    try {
      await api('ai.measureDrive', { path: file })
      await after()
    } catch (e) {
      fail(e)
    } finally {
      setBusy(false)
    }
  }
  return (
    <Card
      title={t('ai.load.title')}
      subtitle={t('ai.load.about')}
      action={
        <Button size="sm" icon={Gauge} busy={busy} onClick={() => void measure()} tip={t('ai.load.measureTip')}>
          {t('ai.load.measure')}
        </Button>
      }
    >
      <KV
        rows={[
          [t('ai.load.first'), l?.seconds == null ? t('ai.ready.notMeasured') : t('ai.load.estimate', { time: seconds(l.seconds) })],
          l && [t('ai.load.drive'), facts([l.drive.model, l.drive.speed && rate(l.drive.speed.value * 1e6)])],
          l && [<AiTerm key="m" k="mmap">{t('ai.load.again')}</AiTerm>, l.again === null ? t('ai.load.notCached') : t('ai.load.cached', { time: seconds(l.again) })],
        ]}
      />
    </Card>
  )
}

const RAMS = [16, 32, 64, 96, 128, 192]

/** The same questions for a PC that doesn't exist yet. */
function Upgrade({ h }: { h: AiHardware }) {
  const { t } = useI18n()
  const [gpu, setGpu] = useState('')
  const [ram, setRam] = useState(0)
  const [options, setOptions] = useState<{ name: string; vram: number }[]>([])
  const chosen = options.find((o) => `${o.name}|${o.vram}` === gpu)
  const q: Query<{ options: { name: string; vram: number }[]; before: AiRow[]; after: AiRow[]; unlocked: number; whole: number }> = useApi('ai.upgrade', { gpu: chosen ? [chosen.name, chosen.vram] : null, ram: ram || null })
  if (q.data && options.length === 0) setOptions(q.data.options)
  const changed = Boolean(chosen || ram)
  const rows = (q.data?.after ?? []).flatMap((r, i) => {
    const [b, n] = [q.data?.before[i]?.cells[0], r.cells[0]]
    return b && n ? [{ id: r.id, name: r.name, b, n }] : []
  })
  return (
    <Card title={t('ai.upgrade.title')} subtitle={t('ai.upgrade.about')}>
      <div className="grid items-start gap-x-10 gap-y-6 xl:grid-cols-[320px_minmax(0,1fr)]">
        <div className="grid grid-cols-2 gap-4 xl:grid-cols-1">
          <Field label={t('ai.upgrade.gpu')}>
            <Select
              label={t('ai.upgrade.gpu')}
              className="w-full"
              value={gpu}
              onChange={setGpu}
              options={[{ value: '', label: main(h)?.name ?? t('ai.upgrade.keepNone') }, ...options.map((o) => ({ value: `${o.name}|${o.vram}`, label: `${o.name} · ${num(o.vram)} GB` }))]}
            />
          </Field>
          <Field label={t('ai.upgrade.ram')}>
            <Select label={t('ai.upgrade.ram')} className="w-full" value={ram} onChange={setRam} options={[{ value: 0, label: t('ai.upgrade.keep', { size: mem(h.ram.total, 0) }) }, ...RAMS.map((v) => ({ value: v, label: `${v} GB` }))]} />
          </Field>
          {changed && q.data && (
            <KV
              className="col-span-full"
              rows={[
                [t('ai.upgrade.unlocked'), `+${q.data.unlocked}`],
                [t('ai.upgrade.whole'), `+${q.data.whole}`],
              ]}
            />
          )}
        </div>
        {changed ? (
          <Table>
            <thead>
              <tr>
                <Th>{t('ai.matrix.model')}</Th>
                <Th>{t('ai.upgrade.before')}</Th>
                <Th>{t('ai.upgrade.after')}</Th>
                <Th right>{t('ai.upgrade.gain')}</Th>
              </tr>
            </thead>
            <tbody>
              {rows.map((r) => {
                const [was, now] = [r.b.plan.tokens, r.n.plan.tokens]
                const gain = was && now ? (now[0] + now[1]) / (was[0] + was[1]) : null
                return (
                  <Tr key={r.id}>
                    <Td grow>{r.name}</Td>
                    <Td>
                      <FitCell plan={r.b.plan} />
                    </Td>
                    <Td>
                      <FitCell plan={r.n.plan} />
                    </Td>
                    <Td right>{gain ? (Math.abs(gain - 1) < 0.02 ? <span className="text-mute">{t('ai.upgrade.same')}</span> : gain < 1 ? `−${pct((1 - gain) * 100)}` : `${num(gain, 1)}×`) : now ? <span className="text-ok">{t('ai.upgrade.new')}</span> : <span className="text-faint">—</span>}</Td>
                  </Tr>
                )
              })}
            </tbody>
          </Table>
        ) : (
          <div className="flex min-h-40 items-center justify-center rounded-lg bg-track px-8 text-center text-[13.5px] text-mute">{t('ai.upgrade.empty')}</div>
        )}
      </div>
    </Card>
  )
}
