let timer: ReturnType<typeof setTimeout> | undefined

/**
 * Solta a memória da tela anterior pouco depois de uma troca. Sem isso o motor de JavaScript só faria a limpeza
 * minutos depois. `gc` existe porque a janela principal abre com `--expose-gc` (`LEAN_ARGS`, em `app.rs`).
 */
export function collectSoon(): void {
  const { gc } = window as { gc?: (o: { type: 'major'; execution: 'async' }) => Promise<void> }
  if (!gc) return
  clearTimeout(timer)
  timer = setTimeout(() => void gc({ type: 'major', execution: 'async' }), 2500)
}
