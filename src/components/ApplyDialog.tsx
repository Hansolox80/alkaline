import { useState, type ReactNode } from 'react'
import { Diff } from '@/components/Diff'
import { Button, Checkbox, Modal, Note } from '@/components/ui'
import { useI18n } from '@/i18n'
import { useApp } from '@/lib/app'
import { fail } from '@/lib/fail'
import { api, errorText } from '@/lib/ipc'
import { persisted, useStore } from '@/lib/store'
import type { ChangeLine } from '@/types/ipc'

const prefs = persisted('apply', { point: true })

/** Confirms a batch change and offers to create a Windows restore point first. */
export function ApplyDialog({
  title,
  items,
  note,
  confirm,
  onApply,
  onClose,
}: {
  title: string
  /** `lines` shows exactly what changes in Windows. Without any item there is nothing to confirm. */
  items: { title: string; hint?: ReactNode; lines?: ChangeLine[] }[]
  note?: ReactNode
  confirm: string
  onApply: () => Promise<void>
  onClose: () => void
}) {
  const { t } = useI18n()
  const app = useApp()
  const { point } = useStore(prefs)
  const [busy, setBusy] = useState<'point' | 'apply' | null>(null)
  const [error, setError] = useState<string | null>(null)
  const safe = Boolean(app?.elevated && point)

  const run = async () => {
    setError(null)
    if (safe) {
      setBusy('point')
      try {
        await api('app.createRestorePoint', { name: `alkaline: ${title}` })
      } catch (e) {
        setBusy(null)
        setError(errorText(e))
        prefs.set({ point: false })
        return
      }
    }
    setBusy('apply')
    try {
      await onApply()
      onClose()
    } catch (e) {
      fail(e)
      setBusy(null)
    }
  }
  return (
    <Modal
      title={title}
      width={items.some((i) => i.lines) ? 620 : 520}
      onClose={() => !busy && onClose()}
      below={
        (items.length > 0 || error) && (
          <>
            {items.length > 0 && (
              <label className="flex items-start gap-2.5">
                <span className="mt-0.5">
                  <Checkbox label={t('apply.pointLabel')} checked={safe} disabled={!app?.elevated || busy !== null} onChange={(v) => prefs.set({ point: v })} />
                </span>
                <span>
                  <span className="block text-ink">{t('apply.pointTitle')}</span>
                  {t('apply.pointHint', { when: app?.elevated ? t('apply.pointTakes') : t('apply.pointAdmin') })}
                </span>
              </label>
            )}
            {error && (
              <div className="mt-3">
                <Note tone="warn">{t('apply.pointFailed', { error })}</Note>
              </div>
            )}
          </>
        )
      }
      footer={
        <>
          <Button disabled={busy !== null} onClick={onClose}>
            {t('common.cancel')}
          </Button>
          <Button variant="primary" busy={busy !== null} disabled={!items.length} onClick={() => void run()}>
            {busy === 'point' ? t('apply.creatingPoint') : busy === 'apply' ? t('apply.applying') : confirm}
          </Button>
        </>
      }
    >
      {items.length > 0 && (
        <ul className="mt-1 rounded-lg border border-line-soft">
          {items.map((i) => (
            <li key={i.title} className="border-b border-line-soft px-3.5 py-2.5 last:border-0">
              <div className="flex items-baseline justify-between gap-4">
                <span className="text-ink">{i.title}</span>
                {i.lines && i.hint && <span className="shrink-0 text-[12px]">{i.hint}</span>}
              </div>
              {!i.lines && i.hint && <div className="mt-0.5 text-[12.5px]">{i.hint}</div>}
              {i.lines && <Diff lines={i.lines} className="mt-1" />}
            </li>
          ))}
        </ul>
      )}
      {note && <div className="mt-3 flex flex-col gap-1.5">{note}</div>}
    </Modal>
  )
}
