/** The control that the person used last. Weakly, or it would keep a whole screen that closed. */
let last: WeakRef<HTMLElement> | undefined

export const lastFocus = (): HTMLElement | undefined => last?.deref()

/** A button of a dialog that closed keeps the focus until the next frame, out of sight. */
const nobody = (): boolean => document.activeElement === document.body || !document.activeElement?.checkVisibility()

/** Gives the focus to a control, now or once it can have it, unless another one has it already. */
export function focusBack(to: HTMLElement | undefined): void {
  if (!nobody() || !to?.isConnected) return
  if (to.matches(':disabled')) last = new WeakRef(to)
  else to.focus({ preventScroll: true })
}

/**
 * A switch that is off while it works loses the focus, and the browser doesn't give it back: the next press of the keyboard would do
 * nothing. It comes back when the switch does, unless the person went elsewhere meanwhile.
 */
export function keepFocus(): void {
  document.addEventListener('focusin', (e) => {
    last = new WeakRef(e.target as HTMLElement)
  })
  document.addEventListener('pointerdown', (e) => {
    if (!lastFocus()?.contains(e.target as Node)) last = undefined
  })
  new MutationObserver(() => focusBack(lastFocus())).observe(document, { subtree: true, attributeFilter: ['disabled'] })
}
