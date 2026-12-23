import { errorCode, errorText } from './ipc'
import { elevate } from './nav'
import { toast } from './toast'

/** Erro de uma ação. A falta de Admin vira convite para o modo completo. */
export function fail(e: unknown): void {
  if (errorCode(e) === 'requires_admin') toast.info(errorText(e), { label: 'Reiniciar como Admin', run: () => void elevate() })
  else toast.error(errorText(e))
}
