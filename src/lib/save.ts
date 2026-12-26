import { t } from '@/i18n'
import type { Commands } from '@/types/ipc'
import { plain } from './format'
import { api, errorText } from './ipc'
import { toast } from './toast'

/** Asks the person where to save a file and then offers to show it. */
export async function saveFile(ext: Commands['export.save']['args']['ext'], name: string, data: string): Promise<void> {
  try {
    const { path } = await api('export.save', { ext, name, data: ext === 'html' ? data : plain(data) })
    if (path) toast.ok(t('export.saved'), { label: t('export.showFolder'), run: () => void api('app.reveal', { target: path }) })
  } catch (e) {
    toast.error(errorText(e))
  }
}
