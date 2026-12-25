import { UserRound } from 'lucide-react'
import { Note, SettingRow, Toggle } from '@/components/ui'
import { useI18n } from '@/i18n'
import { setConfig } from '@/lib/app'
import type { AppInfo } from '@/types/ipc'

/** "Always start as Administrator", in the settings and in the Setup Wizard. Off until the person turns it on. */
export function AlwaysAdmin({ app }: { app: AppInfo }) {
  const { t } = useI18n()
  const on = app.config.always_admin
  return (
    <>
      <SettingRow title={t('settings.alwaysAdmin')} hint={t('settings.alwaysAdminHint')}>
        <Toggle label={t('settings.alwaysAdmin')} checked={on} onChange={(v) => void setConfig({ always_admin: v })} />
      </SettingRow>
      {app.adminAccount === false && (
        <div className="py-3">
          <Note icon={UserRound} tone={on ? 'warn' : 'neutral'}>
            {t('settings.standardAccount')}
          </Note>
        </div>
      )}
    </>
  )
}
