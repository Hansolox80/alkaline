import { Check, Crosshair, EyeOff, Snowflake, Sun, type LucideIcon } from 'lucide-react'
import { useState } from 'react'
import { ApplyDialog } from '@/components/ApplyDialog'
import { Card, cn } from '@/components/ui'
import { useI18n } from '@/i18n'
import { useApp } from '@/lib/app'
import { fail } from '@/lib/fail'
import { list } from '@/lib/format'
import { api } from '@/lib/ipc'
import { toast } from '@/lib/toast'
import type { OptimizerStatus, TweakPlanned, TweakProfile, TweakProfileId } from '@/types/ipc'
import { split } from './rows'
import { choose } from './Tweak'

const ICONS: Record<TweakProfileId, LucideIcon> = { competitive: Crosshair, daily: Sun, cool: Snowflake, private: EyeOff }

/** Four ways of using the PC. Each one shows everything that it changes before changing anything. */
export function Profiles({ d, onChange }: { d: OptimizerStatus; onChange: () => Promise<void> }) {
  const { t } = useI18n()
  const [open, setOpen] = useState<{ id: TweakProfileId; plan: TweakPlanned[] } | null>(null)
  const [busy, setBusy] = useState(false)
  const look = async (p: TweakProfile) => {
    setBusy(true)
    try {
      setOpen({ id: p.id, plan: await api('optimizer.preview', { items: p.items }) })
    } catch (e) {
      fail(e)
    }
    setBusy(false)
  }
  return (
    <Card title={t('optimizer.profiles')} subtitle={t('optimizer.profilesHint')}>
      <div className="grid grid-cols-2 gap-3 xl:grid-cols-4">
        {d.profiles.map((p) => {
          const Icon = ICONS[p.id]
          return (
            <button
              key={p.id}
              type="button"
              disabled={busy}
              onClick={() => void look(p)}
              className="flex min-w-0 flex-col rounded-xl border border-line p-4 text-left transition-colors duration-150 hover:border-line-strong hover:bg-pill-hover/50"
            >
              <span className="flex w-full items-center gap-2.5">
                <Icon size={16} className="shrink-0 text-mute" aria-hidden />
                <span className="min-w-0 truncate font-medium">{t(`optimizer.profile.${p.id}`)}</span>
              </span>
              <span className="mt-1.5 mb-3 text-[13px] leading-[18px] text-mute">{t(`optimizer.profile.${p.id}.about`)}</span>
              {/* The mark takes the room of the icon above it, so the two texts start together. */}
              <span className={cn('num mt-auto flex items-center gap-2.5 text-[13px]', p.left ? 'text-ink' : 'text-mute')}>
                {!p.left && <Check size={13} className="mx-[1.5px] shrink-0" aria-hidden />}
                {p.left ? t('optimizer.profileLeft', { n: p.left }) : t('optimizer.profileDone')}
              </span>
            </button>
          )
        })}
      </div>
      {open && <Preview {...open} onChange={onChange} onClose={() => setOpen(null)} />}
    </Card>
  )
}

function Preview({ id, plan, onChange, onClose }: { id: TweakProfileId; plan: TweakPlanned[]; onChange: () => Promise<void>; onClose: () => void }) {
  const { t } = useI18n()
  const { todo, locked, done, out } = split(plan, useApp()?.elevated ?? false)
  const name = (p: TweakPlanned) => (p.value === 'on' ? p.title : `${p.title}: ${p.name}`)
  const names = (l: TweakPlanned[]) => list(l.map(name))
  const apply = async () => {
    const r = await choose(todo.map(({ id, value }) => ({ id, value })))
    await onChange()
    const restart = todo.some((p) => p.starts === 'restart')
    const text = `${t('optimizer.applied', { n: r.changed })}.`
    if (r.ok) toast.ok(restart ? `${text} ${t('optimizer.finish')}` : text)
  }
  return (
    <ApplyDialog
      title={t(`optimizer.profile.${id}`)}
      confirm={t('optimizer.applyN', { n: todo.length })}
      items={todo.map((p) => ({ title: name(p), lines: p.lines, hint: p.starts === 'now' ? undefined : t(`optimizer.starts.${p.starts}Tip`) }))}
      note={
        <>
          {!todo.length && !locked.length && <p className="text-ink">{t('optimizer.nothingLeft')}</p>}
          {locked.length > 0 && <p>{t('optimizer.lockedOut', { n: locked.length, list: names(locked) })}</p>}
          {done.length > 0 && <p>{t('optimizer.already', { list: names(done) })}</p>}
          {out.map((p) => (
            <p key={p.id}>{`${name(p)}: ${p.reason}`}</p>
          ))}
        </>
      }
      onApply={apply}
      onClose={onClose}
    />
  )
}
