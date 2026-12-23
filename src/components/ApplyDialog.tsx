import { useState, type ReactNode } from 'react'
import { Button, Checkbox, Modal, Note } from '@/components/ui'
import { useApp } from '@/lib/app'
import { fail } from '@/lib/fail'
import { api, errorText } from '@/lib/ipc'
import { persisted, useStore } from '@/lib/store'

const prefs = persisted('apply', { point: true })

/** Confirma uma alteração em lote e oferece criar antes um ponto de restauração do Windows. */
export function ApplyDialog({
  title,
  items,
  note,
  confirm,
  onApply,
  onClose,
}: {
  title: string
  items: { title: string; hint?: ReactNode }[]
  note?: ReactNode
  confirm: string
  onApply: () => Promise<void>
  onClose: () => void
}) {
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
      width={520}
      onClose={() => !busy && onClose()}
      footer={
        <>
          <Button disabled={busy !== null} onClick={onClose}>
            Cancelar
          </Button>
          <Button variant="primary" busy={busy !== null} onClick={() => void run()}>
            {busy === 'point' ? 'Criando o ponto de restauração' : busy === 'apply' ? 'Aplicando' : confirm}
          </Button>
        </>
      }
    >
      <ul className="mt-1 rounded-lg border border-line-soft">
        {items.map((i) => (
          <li key={i.title} className="border-b border-line-soft px-3.5 py-2.5 last:border-0">
            <div className="text-ink">{i.title}</div>
            {i.hint && <div className="mt-0.5 text-[12.5px]">{i.hint}</div>}
          </li>
        ))}
      </ul>
      {note && <p className="mt-3">{note}</p>}
      <label className="mt-4 flex items-start gap-2.5">
        <span className="mt-0.5">
          <Checkbox label="Criar um ponto de restauração antes" checked={safe} disabled={!app?.elevated || busy !== null} onChange={(v) => prefs.set({ point: v })} />
        </span>
        <span>
          <span className="block text-ink">Criar antes um ponto de restauração do Windows</span>
          {app?.elevated ? 'Leva até um minuto.' : 'Disponível no modo completo (Administrador).'} O alkaline já guarda o valor original de cada item, com ou sem ele.
        </span>
      </label>
      {error && (
        <div className="mt-3">
          <Note tone="warn">{error} Você pode continuar sem o ponto de restauração.</Note>
        </div>
      )}
    </Modal>
  )
}
