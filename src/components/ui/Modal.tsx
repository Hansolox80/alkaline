import { useEffect, useRef, type ReactNode } from 'react'
import { createStore, useStore } from '@/lib/store'
import { Button } from './Button'

export function Modal({
  title,
  onClose,
  children,
  footer,
  width = 440,
}: {
  title: ReactNode
  onClose: () => void
  children: ReactNode
  footer?: ReactNode
  width?: number
}) {
  const box = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    // `showModal` prende o foco e trata o Esc de forma nativa.
    const el = box.current
    el?.showModal()
    return () => el?.close()
  }, [])
  return (
    <dialog
      ref={box}
      onCancel={(e) => {
        e.preventDefault()
        onClose()
      }}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose()
      }}
      style={{ width }}
      className="animate-enter m-auto max-h-[86vh] max-w-[92vw] rounded-xl border border-line-strong bg-raised p-0 text-ink shadow-pop backdrop:bg-black/50"
    >
      <div className="flex max-h-[86vh] flex-col p-5">
        <h2 className="text-[16px] font-semibold">{title}</h2>
        <div className="-mx-1 mt-2 min-h-0 overflow-auto px-1 text-[13.5px] text-mute">{children}</div>
        {footer && <div className="mt-5 flex justify-end gap-2">{footer}</div>}
      </div>
    </dialog>
  )
}

interface Question {
  title: string
  body: ReactNode
  confirm: string
  cancel?: string
  danger?: boolean
  resolve: (ok: boolean) => void
}

const question = createStore<Question | null>(null)

/** Pergunta de confirmação. Resolve `true` só se a pessoa confirmar. */
export function ask(q: Omit<Question, 'resolve'>): Promise<boolean> {
  return new Promise((resolve) => {
    question.get()?.resolve(false)
    question.set({ ...q, resolve })
  })
}
/** Fecha a pergunta aberta como se a pessoa tivesse cancelado. */
ask.dismiss = () => {
  question.get()?.resolve(false)
  question.set(null)
}

export function ConfirmHost() {
  const q = useStore(question)
  if (!q) return null
  const end = (ok: boolean) => {
    question.set(null)
    q.resolve(ok)
  }
  return (
    <Modal
      title={q.title}
      onClose={() => end(false)}
      footer={
        <>
          <Button onClick={() => end(false)}>{q.cancel ?? 'Cancelar'}</Button>
          <Button variant={q.danger ? 'danger' : 'primary'} onClick={() => end(true)} autoFocus>
            {q.confirm}
          </Button>
        </>
      }
    >
      {q.body}
    </Modal>
  )
}
