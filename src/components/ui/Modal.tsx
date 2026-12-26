import { useEffect, useRef, type ReactNode } from 'react'
import { useI18n } from '@/i18n'
import { createStore, useStore } from '@/lib/store'
import { Button } from './Button'

export function Modal({
  title,
  onClose,
  children,
  below,
  footer,
  width = 440,
}: {
  title: ReactNode
  onClose: () => void
  children: ReactNode
  /** Under what scrolls, always in sight. */
  below?: ReactNode
  footer?: ReactNode
  width?: number
}) {
  const box = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    // `showModal` traps the focus and handles Esc natively.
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
      className="animate-enter m-auto max-h-[calc(100vh-64px)] max-w-[92vw] rounded-xl border border-line-strong bg-raised p-0 text-ink shadow-pop backdrop:bg-black/50"
    >
      <div className="flex max-h-[calc(100vh-64px)] flex-col p-5">
        <h2 className="text-[16px] font-semibold">{title}</h2>
        <div className="scroll-aside mt-2 -ml-1 min-h-0 pl-1 text-[13.5px] text-mute">{children}</div>
        {below && <div className="mt-4 text-[13.5px] text-mute">{below}</div>}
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

/** Confirmation question. Resolves to `true` only if the person confirms. */
export function ask(q: Omit<Question, 'resolve'>): Promise<boolean> {
  return new Promise((resolve) => {
    question.get()?.resolve(false)
    question.set({ ...q, resolve })
  })
}
/** Closes the open question as if the person had canceled it. */
ask.dismiss = () => {
  question.get()?.resolve(false)
  question.set(null)
}

export function ConfirmHost() {
  const { t } = useI18n()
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
          <Button onClick={() => end(false)}>{q.cancel ?? t('common.cancel')}</Button>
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
