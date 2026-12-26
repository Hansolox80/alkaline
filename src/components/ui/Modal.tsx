import { useLayoutEffect, useRef, type KeyboardEvent, type ReactNode } from 'react'
import { useI18n } from '@/i18n'
import { focusBack, lastFocus } from '@/lib/focus'
import { createStore, useStore } from '@/lib/store'
import { Button } from './Button'

/**
 * A dialog that takes the focus as it opens, and gives it back to the button that opened it. The browser does both, but it only
 * gives it back while the dialog is in the page: so it closes before React takes it out.
 */
export function useDialog() {
  const box = useRef<HTMLDialogElement>(null)
  useLayoutEffect(() => {
    const el = box.current
    const from = lastFocus()
    // It keeps the focus inside and handles Esc by itself.
    el?.showModal()
    // Of a form, the browser would choose the part that scrolls, which comes before the first field.
    const first = el?.querySelector<HTMLElement>('[data-first]') ?? el?.querySelector<HTMLElement>(':is(input:not([type="checkbox"]), select, textarea):enabled')
    first?.focus()
    return () => {
      el?.close()
      // A button that was off while it prepared the dialog had lost the focus before it opened.
      focusBack(from)
    }
  }, [])
  return box
}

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
  const box = useDialog()
  const foot = useRef<HTMLDivElement>(null)
  /** As in the dialogs of Windows, Enter in a field presses the main button, which is the last one. */
  const enter = (e: KeyboardEvent) => {
    if (e.key !== 'Enter' || e.nativeEvent.isComposing || !(e.target as Element).matches('input[type="text"]:not([role="searchbox"])')) return
    foot.current?.querySelector<HTMLButtonElement>(':scope > button:last-child')?.click()
  }
  return (
    <dialog
      ref={box}
      onKeyDown={enter}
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
        {footer && (
          <div ref={foot} className="mt-5 flex justify-end gap-2">
            {footer}
          </div>
        )}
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
          {/* Enter says yes, unless there's something to lose. */}
          <Button data-first={q.danger || undefined} onClick={() => end(false)}>
            {q.cancel ?? t('common.cancel')}
          </Button>
          <Button data-first={!q.danger || undefined} variant={q.danger ? 'danger' : 'primary'} onClick={() => end(true)}>
            {q.confirm}
          </Button>
        </>
      }
    >
      {q.body}
    </Modal>
  )
}
