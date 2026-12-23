import { t } from '@/i18n'
import { errorCode, errorText } from './ipc'
import { elevate } from './nav'
import { toast } from './toast'

/** Error of an action. A missing Admin right becomes an invitation to Full Mode. */
export function fail(e: unknown): void {
  if (errorCode(e) === 'requires_admin') toast.info(errorText(e), { label: t('common.restartAsAdmin'), run: () => void elevate() })
  else toast.error(errorText(e))
}
