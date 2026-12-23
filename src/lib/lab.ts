import { api, errorCode, errorText } from './ipc'
import { toast } from './toast'
import type { LabBoot } from '@/types/ipc'

/** Opens the full-screen test window on the chosen monitor. */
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
    // In the app the window is already closed; in a browser, closes the tab.
    window.close()
  }
}
