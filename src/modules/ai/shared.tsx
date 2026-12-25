import { useEffect, type ReactNode } from 'react'
import { Badge, Button, cn, Note, Select, type BadgeTone } from '@/components/ui'
import { useI18n, type I18n, type PlainKey } from '@/i18n'
import { fail } from '@/lib/fail'
import { num, size } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { useJob, type Job } from '@/lib/job'
import { go } from '@/lib/nav'
import { createStore, useStore } from '@/lib/store'
import type { AiFile, AiFit, AiPlan, AiScan, AiSettings, AiSource } from '@/types/ai'
import type { AiBackend, Commands } from '@/types/ipc'
import { speedText } from './format'
import { ending } from './transcript'

/** Terms of this pillar, explained in the tooltips and in the glossary of the Guides tab. */
export const TERMS = ['token', 'gguf', 'quant', 'kv', 'context', 'flash', 'batch', 'offload', 'moe', 'spill', 'cores', 'ttft', 'tpot', 'mmap', 'template'] as const
export type TermId = (typeof TERMS)[number]

/** Technical term with its explanation on hover, as `Term` does for the rest of the app. */
export function AiTerm({ k, children }: { k: TermId; children?: ReactNode }) {
  const { t } = useI18n()
  return (
    <span tabIndex={0} data-tip={t(`ai.term.${k}.text`)} className="underline decoration-faint decoration-dotted underline-offset-[3px]">
      {children ?? t(`ai.term.${k}.name`)}
    </span>
  )
}

/** Where a model runs, in the words and colors used by every table. */
export const FITS: Record<AiFit, { label: PlainKey; tip: PlainKey; tone: BadgeTone; dot: string }> = {
  gpu: { label: 'ai.fit.gpu', tip: 'ai.fit.gpuTip', tone: 'ok', dot: 'bg-ok-2' },
  split: { label: 'ai.fit.split', tip: 'ai.fit.splitTip', tone: 'warn', dot: 'bg-warn' },
  ram: { label: 'ai.fit.ram', tip: 'ai.fit.ramTip', tone: 'neutral', dot: 'bg-fill' },
  no: { label: 'ai.fit.no', tip: 'ai.fit.noTip', tone: 'crit', dot: 'bg-crit' },
}

export function FitBadge({ fit }: { fit: AiFit }) {
  const { t } = useI18n()
  const f = FITS[fit]
  return (
    <Badge tone={f.tone} tip={t(f.tip)}>
      {t(f.label)}
    </Badge>
  )
}

/** The same in a table: a dot and the speed. */
export function FitCell({ plan, tip }: { plan: Pick<AiPlan, 'fit' | 'tokens'>; tip?: string }) {
  const { t } = useI18n()
  const f = FITS[plan.fit]
  return (
    <span className="inline-flex items-center gap-2 whitespace-nowrap" data-tip={[t(f.tip), tip].filter(Boolean).join(' ')} tabIndex={0}>
      <span className={cn('size-2 shrink-0 rounded-full', f.dot)} aria-hidden />
      <span className={cn('num', plan.fit === 'no' && 'text-mute')}>{plan.tokens ? speedText(plan.tokens) : t(f.label)}</span>
    </span>
  )
}

export function FitLegend() {
  const { t } = useI18n()
  return (
    <div className="flex flex-wrap gap-x-5 gap-y-1 text-[12.5px] text-mute">
      {(Object.keys(FITS) as AiFit[]).map((f) => (
        <span key={f} className="inline-flex items-center gap-2" data-tip={t(FITS[f].tip)}>
          <span className={cn('size-2 rounded-full', FITS[f].dot)} aria-hidden />
          {t(FITS[f].label)}
        </span>
      ))}
    </div>
  )
}

/** What is missing in an answer, and why. */
export function Ending({ x }: { x: Parameters<typeof ending>[0] }) {
  const { t } = useI18n()
  const end = ending(x)
  if (!end) return null
  if (end === 'nothing') return <p className="text-[13px] text-mute">{t('ai.chat.nothing')}</p>
  const n = num(x.stats?.tokens ?? 0)
  return <p className="text-[13px] text-warn">{end === 'cut' ? t('ai.chat.cut', { n }) : t('ai.chat.cutThinking', { n })}</p>
}

/** Label above a control. */
export function Field({ label, children, className }: { label: ReactNode; children: ReactNode; className?: string }) {
  return (
    <div className={cn('min-w-0', className)}>
      <div className="mb-1.5 text-[13px] text-mute">{label}</div>
      {children}
    </div>
  )
}

/** Settings of this pillar, shared by its screens. */
const settings = createStore<AiSettings | null>(null)

export function useAiSettings(): AiSettings | null {
  useEffect(() => {
    api('ai.settings').then(settings.set, fail)
  }, [])
  return useStore(settings)
}

export async function saveAi(patch: Commands['ai.save']['args']): Promise<void> {
  try {
    settings.set(await api('ai.save', patch))
  } catch (e) {
    fail(e)
  }
}

export const setAi = (s: AiSettings) => settings.set(s)

/** The search runs by itself only once: after that, the person asks for it. */
let searched = false

/** Models on the drives of this PC. The first screen that needs the list starts the search. */
export function useModels(): Job<AiScan> {
  const job = useJob('ai.scan', 'ai.scanStart', 'ai.scanStop', 400)
  const never = job.data?.at === 0 && !job.running
  const { start } = job
  useEffect(() => {
    if (!never || searched) return
    searched = true
    void start()
  }, [never, start])
  return job
}

/** A file that writes text and opens in the engine. */
export const canChat = (f: AiFile) => f.format === 'gguf' && f.head?.role === 'text' && !f.problem && f.missing === 0

const SOURCES: Record<Exclude<AiSource, 'downloads' | 'custom'>, string> = {
  ollama: 'Ollama',
  lmstudio: 'LM Studio',
  huggingface: 'Hugging Face',
  jan: 'Jan',
  gpt4all: 'GPT4All',
  llama: 'llama.cpp',
  comfyui: 'ComfyUI',
  webui: 'Stable Diffusion WebUI',
}

/** The program that a model belongs to. */
export const sourceName = (t: I18n['t'], s: AiSource) => (s === 'downloads' ? t('ai.from.downloads') : s === 'custom' ? t('ai.from.custom') : SOURCES[s])

export const fileName = (path: string) => path.split(/[\\/]/).at(-1) ?? path
/** Ollama names its files by their hash. Their real names only come with the search. */
export const hashed = (path: string) => /^sha256-[0-9a-f]{64}$/.test(fileName(path))

const OTHER = '\u0000other'

/** Chooses one of the models found, or any other file. */
export function ModelSelect({ value, onChange, label, disabled, className }: { value: string | null; onChange: (path: string) => void; label: string; disabled?: boolean; className?: string }) {
  const { t } = useI18n()
  const scan = useModels()
  const list = (scan.data?.items ?? []).filter(canChat)
  const known = !value || list.some((f) => f.path === value)
  const pick = async (path: string) => {
    if (path !== OTHER) return path && onChange(path)
    try {
      const chosen = await api('ai.chooseFile')
      if (chosen) onChange(chosen)
    } catch (e) {
      fail(e)
    }
  }
  return (
    <Select
      label={label}
      disabled={disabled}
      className={cn('w-full', className)}
      value={value ?? ''}
      onChange={(v) => void pick(v)}
      options={[
        ...(value ? [] : [{ value: '', label: scan.running ? t('ai.common.searching') : t('ai.common.chooseModel') }]),
        ...(known ? [] : [{ value: value!, label: scan.running && hashed(value!) ? t('ai.common.searching') : fileName(value!) }]),
        ...list.map((f) => ({ value: f.path, label: [f.name, f.head?.quant, size(f.bytes)].filter(Boolean).join(' · ') })),
        { value: OTHER, label: t('ai.common.otherFile') },
      ]}
    />
  )
}

/** Names of the backends of llama.cpp, the same on every screen. */
export const BACKENDS = { cuda13: 'CUDA 13', cuda12: 'CUDA 12', vulkan: 'Vulkan', cpu: 'CPU' } as const

export interface EngineState {
  /** At least one build of llama.cpp is on this PC. */
  ready: boolean
  known: boolean
  builds: AiBackend[]
}

/** The builds of llama.cpp installed by alkaline. */
export function useEngine(): EngineState {
  const q = useApi('components.status')
  const builds = q.data?.items.find((i) => i.id === 'llama')?.builds?.map((b) => b.backend) ?? []
  return { ready: builds.length > 0, known: q.data !== undefined, builds: (Object.keys(BACKENDS) as AiBackend[]).filter((b) => builds.includes(b)) }
}

/** What is still missing to run a model here, with the way to solve it. */
export function Needs({ engine }: { engine: EngineState }) {
  const { t } = useI18n()
  const scan = useModels()
  const none = (scan.data?.at ?? 0) > 0 && !scan.running && !scan.data!.items.some(canChat)
  if (engine.known && !engine.ready)
    return (
      <Note tone="warn" action={<Button size="sm" onClick={() => go('ai.engines')}>{t('ai.need.engineGo')}</Button>}>
        {t('ai.need.engine')}
      </Note>
    )
  if (none)
    return (
      <Note tone="warn" action={<Button size="sm" onClick={() => go('ai.models')}>{t('ai.need.modelGo')}</Button>}>
        {t('ai.need.model')}
      </Note>
    )
  return null
}

/** Text of a value that may not exist. */
export const or = (v: string | null | undefined | false) => v || '—'

/** A line of code ready to be copied. */
export function Code({ children, className }: { children: string; className?: string }) {
  return <pre className={cn('selectable overflow-x-auto rounded-lg border border-line bg-track px-3 py-2.5 font-mono text-[12px] leading-5 wrap-anywhere whitespace-pre-wrap', className)}>{children}</pre>
}

export const cacheName = (c: 'f16' | 'q8' | 'q4') => ({ f16: 'FP16', q8: 'Q8_0', q4: 'Q4_0' })[c]
