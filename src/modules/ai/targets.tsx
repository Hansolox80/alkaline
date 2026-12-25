import { useEffect } from 'react'
import { cn, Select } from '@/components/ui'
import { useI18n } from '@/i18n'
import { fail } from '@/lib/fail'
import { size } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import type { AiEndpoint, AiServer, AiTarget, ServerKind } from '@/types/ai'
import { canChat, fileName, hashed, useAiSettings, useModels } from './shared'
import type { Target } from './talk'

export const SERVERS: Record<ServerKind, string> = {
  ollama: 'Ollama',
  lmstudio: 'LM Studio',
  llama: 'llama.cpp',
  koboldcpp: 'KoboldCpp',
  comfyui: 'ComfyUI',
  webui: 'Stable Diffusion WebUI',
  openwebui: 'Open WebUI',
  textgen: 'TextGen',
  lemonade: 'Lemonade',
  invokeai: 'InvokeAI',
  sillytavern: 'SillyTavern',
  openai: 'OpenAI API',
  other: '?',
}

const id = (x: Target) => ('file' in x ? `f|${x.file}` : `s|${x.server.port}|${x.server.model ?? ''}`)

/** The models that a server can answer with: the ones in its memory come first. */
function models(e: AiEndpoint): AiTarget[] {
  const loaded = e.loaded.map((l) => l.name)
  const names = [...loaded, ...e.models.filter((m) => !loaded.includes(m))]
  return (names.length ? names : [null]).map((model) => ({ port: e.port, kind: e.kind, model }))
}

export interface Targets {
  /** Programs that are on, with the models in their memory. */
  servers: AiEndpoint[]
  options: { value: string; label: string; group: string; target: Target; name: string }[]
  /** Still looking for models and servers. */
  busy: boolean
}

/** Everyone who can answer on this PC: files that alkaline opens, and models of the servers that are on. */
export function useTargets(): Targets {
  const { t } = useI18n()
  const scan = useModels()
  const servers = useApi('ai.endpoints')
  const own = useApi('ai.server')
  const port = own.data?.launch?.port
  const files = (scan.data?.items ?? []).filter(canChat)
  return {
    busy: scan.running || (servers.loading && !servers.data),
    servers: servers.data ?? [],
    options: [
      ...files.map((f) => ({ value: id({ file: f.path }), label: [f.name, f.head?.quant && !f.name.includes(f.head.quant) ? f.head.quant : null, size(f.bytes)].filter(Boolean).join(' · '), group: t('ai.to.files'), target: { file: f.path }, name: f.name })),
      ...(servers.data ?? [])
        // The managed server already appears as its file.
        .filter((e) => e.chats && e.port !== port)
        .flatMap((e) => models(e).map((server) => ({ value: id({ server }), label: server.model ?? SERVERS[e.kind], group: t('ai.to.server', { name: `${SERVERS[e.kind]} :${e.port}` }), target: { server }, name: server.model ?? SERVERS[e.kind] }))),
    ],
  }
}

/** The model that answers when nobody chose yet: the one of the managed server, or the first one found. */
export function useFirst(all: Targets, value: Target | null, set: (t: Target) => void): void {
  const settings = useAiSettings()
  const model = settings?.server.model
  const first = settings ? (model ? { file: model } : all.options[0]?.target) : undefined
  const known = value !== null
  const key = first && id(first)
  useEffect(() => {
    if (!known && first) set(first)
  }, [known, key])
}

const OTHER = '\u0000other'

export function TargetSelect({ all, value, onChange, disabled, label, className }: { all: Targets; value: Target | null; onChange: (t: Target) => void; disabled?: boolean; label: string; className?: string }) {
  const { t } = useI18n()
  const now = value && id(value)
  const listed = all.options.some((o) => o.value === now)
  const pick = async (v: string) => {
    const o = all.options.find((x) => x.value === v)
    if (o) return onChange(o.target)
    if (v !== OTHER) return
    try {
      const file = await api('ai.chooseFile')
      if (file) onChange({ file })
    } catch (e) {
      fail(e)
    }
  }
  return (
    <Select
      label={label}
      disabled={disabled}
      className={cn('min-w-0', className)}
      value={now ?? ''}
      onChange={(v) => void pick(v)}
      options={[
        ...(now ? [] : [{ value: '', label: all.busy ? t('ai.common.searching') : t('ai.to.none') }]),
        ...(now && !listed ? [{ value: now, label: all.busy && 'file' in value && hashed(value.file) ? t('ai.common.searching') : nameOf(all, value) }] : []),
        ...all.options.map(({ value, label, group }) => ({ value, label, group })),
        { value: OTHER, label: t('ai.common.otherFile') },
      ]}
    />
  )
}

/** Short name of who answers, for the titles. */
export function nameOf(all: Targets, x: Target | null): string {
  if (!x) return ''
  return all.options.find((o) => o.value === id(x))?.name ?? ('file' in x ? fileName(x.file).replace(/\.gguf$/i, '') : (x.server.model ?? SERVERS[x.server.kind]))
}

/** Is the model already in the memory? Then the first message doesn't have to open it. */
export function isOpen(all: Targets, x: Target | null, own: AiServer | undefined): boolean {
  if (!x) return false
  if ('file' in x) return own?.phase === 'ready' && own.launch?.model === x.file
  return all.servers.some((e) => e.port === x.server.port && (x.server.model === null || e.loaded.some((l) => l.name === x.server.model)))
}
