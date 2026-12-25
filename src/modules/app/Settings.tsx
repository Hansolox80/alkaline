import { ExternalLink, FolderOpen, Power, TriangleAlert } from 'lucide-react'
import { lazy, Suspense } from 'react'
import { Button, Card, KV, Loading, Note, Page, Segmented, SettingRow, Toggle, ask } from '@/components/ui'
import { LANGUAGES, useI18n } from '@/i18n'
import { openExternal, setConfig, setLang, toggleTheme, useApp } from '@/lib/app'
import { useAutostart } from '@/lib/autostart'
import { num } from '@/lib/format'
import { api, errorText } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import { fadeTo, setupStore } from '@/lib/setup'
import { useTheme } from '@/lib/theme'
import { toast } from '@/lib/toast'
import { CURRENCIES, TEMP_UNITS } from '@/lib/units'
import { AlwaysAdmin } from './AlwaysAdmin'

const ComponentsList = lazy(() => import('@/modules/components/ComponentsList'))

/** In milliseconds. */
const INTERVALS = [500, 1000, 2000, 5000]

export default function Settings() {
  const { t, lang } = useI18n()
  const app = useApp()
  const theme = useTheme()
  if (!app) return <Loading />
  const c = app.config
  return (
    <Page title={t('settings.title')} subtitle={t('settings.subtitle')}>
      <Card title={t('comp.title')}>
        <Suspense fallback={<Loading />}>
          <ComponentsList collapse />
        </Suspense>
      </Card>

      <Card title={t('settings.units')}>
        <SettingRow title={t('settings.language')}>
          <Segmented label={t('settings.language')} options={LANGUAGES.map((l) => ({ value: l.id, label: l.name }))} value={lang} onChange={(v) => void setLang(v)} />
        </SettingRow>
        <SettingRow title={t('settings.temperature')}>
          <Segmented label={t('settings.temperature')} options={TEMP_UNITS} value={c.temperatureUnit} onChange={(v) => void setConfig({ temperatureUnit: v })} />
        </SettingRow>
        <SettingRow title={t('settings.currency')} hint={t('settings.currencyHint')}>
          <Segmented label={t('settings.currency')} options={CURRENCIES} value={c.currency} onChange={(v) => void setConfig({ currency: v })} />
        </SettingRow>
      </Card>

      <Card title={t('palette.themeHint')}>
        <SettingRow title={t('settings.theme')}>
          <Segmented
            label={t('settings.theme')}
            options={[
              { value: 'dark', label: t('settings.dark') },
              { value: 'light', label: t('settings.light') },
            ]}
            value={theme}
            onChange={(v) => v !== theme && void toggleTheme()}
          />
        </SettingRow>
      </Card>

      <Card title={t('settings.window')}>
        <SettingRow title={t('settings.closeToTray')} hint={t('settings.closeToTrayHint')}>
          <Toggle label={t('settings.closeToTray')} checked={c.closeToTray} onChange={(v) => void setConfig({ closeToTray: v })} />
        </SettingRow>
        <SettingRow title={t('settings.startMinimized')} hint={t('settings.startMinimizedHint')}>
          <Toggle label={t('settings.startMinimized')} checked={c.startMinimized} onChange={(v) => void setConfig({ startMinimized: v })} />
        </SettingRow>
      </Card>

      <Card title={t('settings.permissions')}>
        <AlwaysAdmin app={app} />
        <WithWindows elevated={app.elevated} always={c.always_admin} />
      </Card>

      <Card title={t('settings.telemetry')}>
        <SettingRow title={t('settings.interval')} hint={t('settings.intervalHint')}>
          <Segmented label={t('settings.interval')} options={INTERVALS.map((ms) => ({ value: ms, label: `${num(ms / 1000, 1, 0)} s` }))} value={c.intervalMs} onChange={(v) => void setConfig({ intervalMs: v })} />
        </SettingRow>
        <SettingRow title={t('settings.wakeDgpu')} hint={t('settings.wakeDgpuHint')}>
          <Toggle label={t('settings.wakeDgpu')} checked={c.wakeDgpu} onChange={(v) => void setConfig({ wakeDgpu: v })} />
        </SettingRow>
        <SettingRow title={t('settings.auditOnOpen')} hint={t('settings.auditOnOpenHint')}>
          <Toggle label={t('settings.auditOnOpen')} checked={c.auditOnOpen} onChange={(v) => void setConfig({ auditOnOpen: v })} />
        </SettingRow>
      </Card>

      <Card>
        <SettingRow title={t('settings.wizard')} hint={t('settings.wizardHint')}>
          <Button onClick={() => fadeTo(() => setupStore.set(1))}>{t('settings.wizardAgain')}</Button>
        </SettingRow>
      </Card>

      <Card title={t('settings.about')}>
        <KV
          rows={[
            [t('common.version'), app.brand.display],
            [t('settings.mode'), app.elevated ? t('settings.fullMode') : t('settings.standardMode')],
            ['WebView2', app.webview],
            [t('settings.dataDir'), app.dataDir],
          ]}
        />
        <p className="mt-4 text-[13px] text-mute">
          {t('settings.offline')}
        </p>
        {app.errorLog && (
          <div className="mt-4">
            <Note
              tone="warn"
              action={
                <Button size="sm" onClick={() => void api('app.reveal', { target: app.errorLog! }).catch((e) => toast.error(errorText(e)))}>
                  {t('restore.showFile')}
                </Button>
              }
            >
              {t('settings.internalError')}
            </Note>
          </div>
        )}
        <div className="mt-4 flex gap-2">
          <Button icon={ExternalLink} onClick={() => void openExternal(app.brand.repository)}>
            {t('settings.project')}
          </Button>
          <Button icon={FolderOpen} onClick={() => void api('app.reveal', { target: app.dataDir }).catch((e) => toast.error(errorText(e)))}>
            {t('settings.openData')}
          </Button>
          <Button
            icon={Power}
            onClick={async () => {
              const ok = await ask({ title: t('settings.quitTitle'), body: t('settings.quitBody'), confirm: t('settings.quit') })
              if (ok) void api('app.window', { action: 'quit' }).catch((e) => toast.error(errorText(e)))
            }}
          >
            {t('settings.quitAll')}
          </Button>
        </div>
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
