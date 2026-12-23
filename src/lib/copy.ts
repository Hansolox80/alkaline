import { toast } from './toast'

/** Copia um texto e avisa. Falha, por exemplo, quando outro programa está segurando a área de transferência. */
export async function copy(text: string, done: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(text)
    toast.ok(done)
  } catch {
    toast.error('Não foi possível copiar. Tente de novo.')
  }
}
