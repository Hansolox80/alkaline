import { Button, Card, Loading, Page, Segmented, SettingRow, Toggle } from '@/components/ui'
import { LANGUAGES, useI18n } from '@/i18n'
import { setConfig, setLang, toggleTheme, useApp } from '@/lib/app'
import { num } from '@/lib/format'
import { fadeTo, setupStore } from '@/lib/setup'
import { useTheme } from '@/lib/theme'
import { CURRENCIES, TEMP_UNITS } from '@/lib/units'

/** In milliseconds. */
const INTERVALS = [500, 1000, 2000, 5000]

export default function General() {
  const { t, lang } = useI18n()
  const app = useApp()
  const theme = useTheme()
  if (!app) return <Loading />
  const c = app.config
  return (
    <Page title={t('nav.settings.general.title')} subtitle={t('settings.subtitle')}>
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

      <Card title={t('settings.window')}>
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
        <SettingRow title={t('settings.closeToTray')} hint={t('settings.closeToTrayHint')}>
          <Toggle label={t('settings.closeToTray')} checked={c.closeToTray} onChange={(v) => void setConfig({ closeToTray: v })} />
        </SettingRow>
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
    </Page>
  )
}
