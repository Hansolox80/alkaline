import { useEffect } from 'react'
import { cn, Select } from '@/components/ui'
import { useI18n } from '@/i18n'
import { fail } from '@/lib/fail'
import { facts, size } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import type { AiRuntime, AiServer } from '@/types/ai'
import { firstOf, idOf, listed, noModel, sameTarget, setRuntimes, speaker, useRuntime, useRuntimes, type Target } from './runtimes'
import { canChat, hashed, useAiSettings, useModels } from './shared'

/** Asks which programs there are, once or again and again, for the screens that show something about them. */
export function useLiveRuntimes(every?: number): void {
  const q = useApi('ai.runtimes', undefined, { every })
  useEffect(() => {
    if (q.data) setRuntimes(q.data)
  }, [q.data])
}

export interface Targets {
  options: { value: string; label: string; group: string; target: Target; name: string }[]
  /** Who answers when nobody chose. */
  first: Target | null
  /** Files on the drive also answer, opened by alkaline. */
  files: boolean
  /** Still looking for models. */
  busy: boolean
  /** What the list says when it has no model. */
  none: string
}

/** The models of the active engine and, for the Arena, also the ones of everybody else that is on. */
export function useTargets(everybody = false): Targets {
  const { t } = useI18n()
  const all = useRuntimes()
  const active = useRuntime()
  const settings = useAiSettings()
  const llama = all?.rows.find((r) => r.id === 'llama')
  const files = active?.id === 'llama' || (everybody && llama?.installed === true)
  const scan = useModels(files)
  const mine = (files ? (scan.data?.items ?? []) : []).filter(canChat).map((f) => ({
    value: idOf({ file: f.path }),
    label: facts([f.name, f.head?.quant && !f.name.includes(f.head.quant) ? f.head.quant : null, size(f.bytes)]),
    group: t('ai.to.files'),
    target: { file: f.path },
    name: f.name,
  }))
  const theirs = (r: AiRuntime) =>
    listed(r).map(({ model, label }) => {
      const target = { runtime: r.id, model }
      return { value: idOf(target), label, group: r.name, target, name: model }
    })
  const others = (all?.rows ?? []).filter((r) => r.id !== 'llama' && r.state === 'on' && r.id !== active?.id)
  const own = active?.id === 'llama' ? mine : active ? theirs(active) : []
  const options = everybody ? [...own, ...others.flatMap(theirs), ...(active?.id === 'llama' ? [] : mine)] : own
  const file = settings?.server.model
  return {
    options,
    files,
    busy: all === null || (files && scan.running),
    none: noModel(t, active),
    first: active?.id !== 'llama' ? active && firstOf(active) : settings ? (file ? { file } : (options[0]?.target ?? null)) : null,
  }
}

/** Goes to the model of the active engine when nobody chose yet, and when the choice is of an engine that is no longer in use. */
export function useFirst(all: Targets, value: Target | null, set: (t: Target) => void): void {
  const { first, options, files } = all
  // A file from outside the list is still a choice of the person.
  const fits = value !== null && (('file' in value && files) || options.some((o) => sameTarget(o.target, value)) || sameTarget(first, value))
  const key = first && idOf(first)
  useEffect(() => {
    if (!fits && first) set(first)
  }, [fits, key])
}

const OTHER = '\u0000other'

export function TargetSelect({ all, value, onChange, disabled, label, className }: { all: Targets; value: Target | null; onChange: (t: Target) => void; disabled?: boolean; label: string; className?: string }) {
  const { t } = useI18n()
  const now = value && idOf(value)
  const known = all.options.some((o) => o.value === now)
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
        ...(now ? [] : [{ value: '', label: all.busy ? t('ai.common.searching') : all.none }]),
        ...(now && !known ? [{ value: now, label: all.busy && 'file' in value && hashed(value.file) ? t('ai.common.searching') : nameOf(all, value) }] : []),
        ...all.options.map(({ value, label, group }) => ({ value, label, group })),
        ...(all.files ? [{ value: OTHER, label: t('ai.common.otherFile') }] : []),
      ]}
    />
  )
}

/** Short name of who answers, for the titles. */
export function nameOf(all: Targets, x: Target | null): string {
  if (!x) return ''
  return all.options.find((o) => o.value === idOf(x))?.name ?? speaker(x)
}

/** Is the model already in the memory? Then the first message doesn't have to open it. */
export function useIsOpen(x: Target | null, own: AiServer | undefined): boolean {
  const all = useRuntimes()
  if (!x) return false
  if ('file' in x) return own?.phase === 'ready' && own.launch?.model === x.file
  return all?.rows.some((r) => r.id === x.runtime && r.loaded.some((l) => l.name === x.model)) ?? false
}
