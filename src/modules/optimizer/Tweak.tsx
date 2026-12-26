import { Info, Lock, Undo2 } from 'lucide-react'
import { useState, type ReactNode } from 'react'
import { Badge, IconButton, Select, Toggle } from '@/components/ui'
import { useI18n } from '@/i18n'
import { useApp } from '@/lib/app'
import { fail } from '@/lib/fail'
import { dateTime } from '@/lib/format'
import { api } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import { toast } from '@/lib/toast'
import type { TweakChoice, TweakRow } from '@/types/ipc'

/** Says how it went: what failed, or that Windows has to restart. */
export async function choose(items: { id: TweakRow['id']; value: TweakChoice }[]): Promise<{ changed: number; ok: boolean }> {
  const r = await api('optimizer.set', { items })
  if (r.failed.length) toast.error(r.failed.map((f) => `${f.title}: ${f.message}`).join(' '))
  return { changed: r.changed, ok: !r.failed.length }
}

export function Tweak({ x, onChange }: { x: TweakRow; onChange: () => Promise<void> }) {
  const { t } = useI18n()
  const elevated = useApp()?.elevated ?? false
  const [busy, setBusy] = useState(false)
  const locked = x.needsAdmin && !elevated
  const run = async (f: () => Promise<unknown>) => {
    setBusy(true)
    await f().catch(fail)
    await onChange().catch(fail)
    setBusy(false)
  }
  const set = (value: TweakChoice) => void run(() => choose([{ id: x.id, value }]))
  const more = [x.more, x.writes.length > 0 && t('optimizer.writes', { list: x.writes.join(', ') })].filter(Boolean).join('\n\n')
  return (
    <li className="flex items-center gap-5 border-b border-line-soft py-3.5 first:pt-0 last:border-0 last:pb-0">
      <div className="min-w-0 flex-1">
        <div className="flex flex-wrap items-center gap-x-2 gap-y-2">
          <span className="font-medium">{x.title}</span>
          <span tabIndex={0} role="note" aria-label={more} data-tip={more} className="shrink-0 text-faint hover:text-mute">
            <Info size={14} aria-hidden />
          </span>
          <Badge tip={t(x.level === 'safe' ? 'optimizer.level.safeTip' : 'optimizer.level.advancedTip')}>{t(`optimizer.level.${x.level}`)}</Badge>
          {x.needsAdmin && <Badge>{t('optimizer.needsAdmin')}</Badge>}
          {x.pending ? (
            <Badge tone="warn">{t('optimizer.needsReboot')}</Badge>
          ) : (
            x.starts !== 'now' && <Badge tip={t(`optimizer.starts.${x.starts}Tip`)}>{t(`optimizer.starts.${x.starts}`)}</Badge>
          )}
        </div>
        <p className="mt-1 text-[13px] text-mute">{x.fixed ? x.note : x.detail}</p>
        {x.note && !x.fixed && <p className="mt-0.5 text-[13px] text-mute">{x.note}</p>}
      </div>
      {x.changed !== null && !locked && (
        <IconButton
          icon={Undo2}
          label={t('optimizer.undo', { when: dateTime(x.changed) })}
          disabled={busy}
          onClick={() => void run(() => api('optimizer.undo', { tweak: x.id }))}
        />
      )}
      <Control x={x} locked={locked} busy={busy} onSet={set} />
    </li>
  )
}

/** What only changes in Full Mode. The click asks Windows for it. */
export function AdminLock({ children }: { children: ReactNode }) {
  const { t } = useI18n()
  return (
    <button type="button" data-tip={t('sensor.adminTip')} onClick={() => void elevate()} className="flex items-center gap-1.5 text-[13px] text-mute hover:text-ink">
      <Lock size={13} aria-hidden />
      {children}
    </button>
  )
}

function Control({ x, locked, busy, onSet }: { x: TweakRow; locked: boolean; busy: boolean; onSet: (v: TweakChoice) => void }) {
  const { t } = useI18n()
  const name = x.choices.find((c) => c.id === x.value)?.name ?? t('optimizer.other')
  if (x.fixed && x.value === null) return <span className="text-[13px] text-mute">{t('optimizer.unavailable')}</span>
  if (locked) return <AdminLock>{name}</AdminLock>
  if (x.choices.length === 2) return <Toggle label={x.title} checked={x.value === 'on'} disabled={busy || x.fixed} onChange={(on) => onSet(on ? 'on' : 'off')} />
  // Something that isn't any of the choices is in use: it shows, but it can't be chosen.
  const options = x.choices.map((c) => ({ value: c.id as TweakChoice | '', label: c.name }))
  return (
    <Select
      className="w-56"
      label={x.title}
      value={x.value ?? ''}
      disabled={busy || x.fixed}
      options={x.value === null ? [{ value: '' as const, label: name }, ...options] : options}
      onChange={(v) => v && onSet(v)}
    />
  )
}
