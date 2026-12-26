import { t } from '@/i18n'
import { plain } from './format'
import { toast } from './toast'

/** Copies a text and says so. It fails, for instance, when another program is holding the clipboard. */
export async function copy(text: string, done: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(plain(text))
    toast.ok(done)
  } catch {
    toast.error(t('toast.copyFailed'))
  }
}
