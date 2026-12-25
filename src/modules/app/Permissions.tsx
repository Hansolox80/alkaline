import { ShieldCheck, TriangleAlert } from 'lucide-react'
import { Button, Card, Loading, Note, Page, Segmented, SettingRow, Toggle } from '@/components/ui'
import { useI18n } from '@/i18n'
import { setConfig, useApp } from '@/lib/app'
import { useAutostart } from '@/lib/autostart'
import { elevate } from '@/lib/nav'
import { AlwaysAdmin } from './AlwaysAdmin'

export default function Permissions() {
  const { t } = useI18n()
  const app = useApp()
  if (!app) return <Loading />
  const c = app.config
  return (
    <Page title={t('nav.settings.permissions.title')} subtitle={t('settings.permissionsAbout')}>
      <Card title={t('settings.permissions')}>
        <SettingRow title={t('settings.mode')} hint={app.elevated ? t('setup.fullActiveHint') : t('setup.modeHint')}>
          {app.elevated ? (
            <span className="inline-flex items-center gap-1.5 text-[13px] text-mute">
              <ShieldCheck size={15} className="text-ok-2" aria-hidden />
              {t('settings.fullMode')}
            </span>
          ) : (
            <Button icon={ShieldCheck} onClick={() => void elevate()}>
              {t('banner.unlock')}
            </Button>
          )}
        </SettingRow>
        <AlwaysAdmin app={app} />
      </Card>

      <Card title={t('settings.startup')}>
        <WithWindows elevated={app.elevated} always={c.always_admin} />
        <SettingRow title={t('settings.startMinimized')} hint={t('settings.startMinimizedHint')}>
          <Toggle label={t('settings.startMinimized')} checked={c.startMinimized} onChange={(v) => void setConfig({ startMinimized: v })} />
        </SettingRow>
      </Card>
    </Page>
  )
}

/** Open with Windows. Full Mode uses a scheduled task, which doesn't show the Administrator prompt at every startup. */
function WithWindows({ elevated, always }: { elevated: boolean; always: boolean }) {
  const { t } = useI18n()
  const { mode, moved, busy, set } = useAutostart()
  return (
    <>
      <SettingRow title={t('restore.autostart')} hint={t('settings.autostartHint')}>
        <Segmented
          label={t('restore.autostart')}
          value={mode}
          onChange={(m) => void set(m)}
          options={[
            { value: 'off', label: t('settings.no'), disabled: busy },
            { value: 'normal', label: t('settings.normal'), disabled: busy },
            { value: 'full', label: t('settings.full'), disabled: busy, ...(elevated ? {} : { tip: t('settings.fullTip') }) },
          ]}
        />
      </SettingRow>
      {always && mode === 'normal' && (
        <div className="py-3">
          <Note
            action={
              <Button size="sm" busy={busy} onClick={() => (elevated ? void set('full') : void elevate())}>
                {elevated ? t('settings.useFull') : t('common.restartAsAdmin')}
              </Button>
            }
          >
            {t('settings.signIn')}
          </Note>
        </div>
      )}
      {moved && (
        <div className="py-3">
          <Note
            tone="warn"
            icon={TriangleAlert}
            action={
              <Button size="sm" busy={busy} onClick={() => void set(mode)}>
                {t('settings.fix')}
              </Button>
            }
          >
            {t('settings.moved')}
          </Note>
        </div>
      )}
    </>
  )
}
