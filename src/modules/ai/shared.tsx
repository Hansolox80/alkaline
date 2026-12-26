import { useEffect, type ReactNode } from 'react'
import { Badge, cn, NumberInput, Segmented, Select, type BadgeTone } from '@/components/ui'
import { useI18n, type I18n, type PlainKey } from '@/i18n'
import { fail } from '@/lib/fail'
import { facts, num, size } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { useJob, type Job } from '@/lib/job'
import { createStore, useStore } from '@/lib/store'
import type { AiFile, AiFit, AiPlan, AiScan, AiSettings, AiSource } from '@/types/ai'
import type { AiBackend, Commands } from '@/types/ipc'
import { speedText } from './format'
import { fileName } from './runtimes'
import { ending } from './transcript'

export { fileName }

/** Terms of this pillar, explained in the tooltips and in the glossary of the Guides tab. */
export const TERMS = ['token', 'gguf', 'quant', 'kv', 'context', 'flash', 'batch', 'offload', 'moe', 'spill', 'cores', 'ttft', 'tpot', 'mmap', 'template'] as const
export type TermId = (typeof TERMS)[number]

/** Technical term with its explanation on hover, as `Term` does for the rest of the app. `more` = what it means here. */
export function AiTerm({ k, more, children }: { k: TermId; more?: string; children?: ReactNode }) {
  const { t } = useI18n()
  return (
    <span tabIndex={0} data-tip={[t(`ai.term.${k}.text`), more].filter(Boolean).join(' ')} className="underline decoration-faint decoration-dotted underline-offset-[3px]">
      {children ?? t(`ai.term.${k}.name`)}
    </span>
  )
}

/** Size of a model and, in a mixture of experts, how much of it works at a time. */
export function Params({ billions, active }: { billions: number; active: number | null }) {
  const { t } = useI18n()
  const total = num(billions, billions < 10 ? 1 : 0, 0)
  if (active === null) return `${total} B`
  return <AiTerm k="moe" more={t('ai.matrix.active', { active: num(active, 1), total })}>{`${total} B`}</AiTerm>
}

/** Where a model runs, in the words used by every table. */
export const FITS: Record<AiFit, { label: PlainKey; short: PlainKey; tip: PlainKey; tone: BadgeTone }> = {
  gpu: { label: 'ai.fit.gpu', tip: 'ai.fit.gpuTip', short: 'ai.fit.gpuShort', tone: 'neutral' },
  split: { label: 'ai.fit.split', tip: 'ai.fit.splitTip', short: 'ai.fit.splitShort', tone: 'neutral' },
  ram: { label: 'ai.fit.ram', tip: 'ai.fit.ramTip', short: 'ai.fit.ramShort', tone: 'neutral' },
  no: { label: 'ai.fit.no', tip: 'ai.fit.noTip', short: 'ai.fit.no', tone: 'warn' },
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

/** The same in a table: the speed and, in a few letters, where. */
export function FitCell({ plan, tip }: { plan: Pick<AiPlan, 'fit' | 'tokens'>; tip?: string }) {
  const { t } = useI18n()
  const f = FITS[plan.fit]
  const runs = plan.fit !== 'no'
  return (
    <span className="num whitespace-nowrap" data-tip={[t(f.tip), tip].filter(Boolean).join(' ')} tabIndex={0}>
      {runs && plan.tokens && `${speedText(plan.tokens)} `}
      <span className={runs ? 'text-mute' : 'text-faint'}>{t(f.short)}</span>
    </span>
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
export function useModels(needed = true): Job<AiScan> {
  const job = useJob('ai.scan', 'ai.scanStart', 'ai.scanStop', 400)
  const never = needed && job.data?.at === 0 && !job.running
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
  textgen: 'TextGen',
  invokeai: 'InvokeAI',
  swarmui: 'SwarmUI',
  fooocus: 'Fooocus',
  sdnext: 'SD.Next',
  stabilitymatrix: 'Stability Matrix',
}

/** The program that a model belongs to. */
export const sourceName = (t: I18n['t'], s: AiSource) => (s === 'downloads' ? t('ai.from.downloads') : s === 'custom' ? t('ai.from.custom') : SOURCES[s])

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
        ...list.map((f) => ({ value: f.path, label: facts([f.name, f.head?.quant, size(f.bytes)]) })),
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

/** A number that somebody else chooses, unless the person does. */
export function Auto({ label, value, start, min = 0, max, onChange }: { label: string; value: number | null; start: number; min?: number; max: number; onChange: (v: number | null) => void }) {
  const { t } = useI18n()
  return (
    <div className="flex items-center gap-2">
      <Segmented
        label={label}
        value={value === null ? 'auto' : 'own'}
        onChange={(v) => onChange(v === 'auto' ? null : Math.max(min, start))}
        options={[
          { value: 'auto', label: t('ai.common.auto') },
          { value: 'own', label: t('ai.common.manual') },
        ]}
      />
      {value !== null && <NumberInput label={label} width="w-20" min={min} max={max} value={value} onCommit={onChange} />}
    </div>
  )
}

/** Sizes of conversation that the person can choose. */
export const CONTEXTS = [2048, 4096, 8192, 16384, 32768, 65536, 131072]

/** Text of a value that may not exist. */
export const or = (v: string | null | undefined | false) => v || '—'

/** A line of code ready to be copied. An option of a command (`-ngl`) stays in one piece where the line breaks. */
export function Code({ children, className }: { children: string; className?: string }) {
  return (
    <pre className={cn('selectable overflow-x-auto rounded-lg border border-line bg-track px-3 py-2.5 font-mono text-[12px] leading-5 wrap-anywhere whitespace-pre-wrap', className)}>
      {children.split(/(?<=^|\s)(--?\w[\w-]*)/).map((part, i) =>
        i % 2 ? (
          <span key={i} className="whitespace-nowrap">
            {part}
          </span>
        ) : (
          part
        ),
      )}
    </pre>
  )
}
