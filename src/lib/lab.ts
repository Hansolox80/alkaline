import { api, errorCode, errorText } from './ipc'
import { toast } from './toast'
import type { LabBoot } from '@/types/ipc'

/** Abre a janela de testes em tela cheia no monitor escolhido. */
export async function openLab(boot: LabBoot): Promise<void> {
  try {
    await api('app.lab', boot)
  } catch (e) {
    if (import.meta.env.DEV && errorCode(e) === 'unsupported') window.open(`/?lab=${encodeURIComponent(JSON.stringify(boot))}${location.search.replace('?', '&')}`)
    else toast.error(errorText(e))
  }
}

export async function closeLab(): Promise<void> {
  try {
    await api('app.labClose')
  } finally {
    // No aplicativo a janela já foi fechada; no navegador, fecha a aba.
    window.close()
  }
}
