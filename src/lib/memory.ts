let timer: ReturnType<typeof setTimeout> | undefined

/**
 * Frees the memory of the previous screen shortly after a change. Without this the JavaScript engine would only
 * clean up minutes later. `gc` exists because the main window opens with `--expose-gc` (`LEAN_ARGS`, in `app.rs`).
 */
export function collectSoon(): void {
  const { gc } = window as { gc?: (o: { type: 'major'; execution: 'async' }) => Promise<void> }
  if (!gc) return
  clearTimeout(timer)
  timer = setTimeout(() => void gc({ type: 'major', execution: 'async' }), 2500)
}
