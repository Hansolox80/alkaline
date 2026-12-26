import { Check, Plus, ShieldCheck } from 'lucide-react'
import { lazy, Suspense, useState, type ReactNode } from 'react'
import { Badge, Button, Card, Checkbox, Choices, KV, Loading, Logo, Note, NumberInput, Segmented, SettingRow, Term, Toggle } from '@/components/ui'
import { LANGUAGES, useI18n } from '@/i18n'
import { setConfig, setLang, toggleTheme } from '@/lib/app'
import { useAutostart } from '@/lib/autostart'
import { summary } from '@/lib/components'
import { money, num } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import { AFTER_MODE } from '@/lib/setup'
import { useTheme, type Theme } from '@/lib/theme'
import { AlwaysAdmin } from '@/modules/app/AlwaysAdmin'
import { CURRENCIES, currencySign, TEMP_UNITS, tempUnit } from '@/lib/units'
import type { StepProps } from './Setup'

const ComponentsList = lazy(() => import('@/modules/components/ComponentsList'))

function Title({ children, hint }: { children: ReactNode; hint: ReactNode }) {
  return (
    <header className="mb-6">
      <h1 tabIndex={-1} className="text-[24px] leading-8 font-semibold tracking-[-0.01em] outline-none">
        {children}
      </h1>
      <p className="mt-1 text-[14px] text-mute">{hint}</p>
    </header>
  )
}

export function Welcome({ app }: StepProps) {
  const { t, lang } = useI18n()
  return (
    <div className="flex flex-1 flex-col">
      <div className="flex flex-1 flex-col items-center justify-center pb-8 text-center [@media(max-height:520px)]:pb-4">
        {/* In a very low window, the choice of the language matters more than the picture. */}
        <div className="mb-5 [@media(max-height:640px)]:hidden">
          <Logo size={68} stroke={1.1} />
        </div>
        <h1 tabIndex={-1} className="text-[38px] leading-11 font-semibold tracking-[-0.03em] outline-none">
          alkaline
        </h1>
        <p className="mt-1.5 text-[15px] text-mute [@media(max-height:520px)]:hidden">{t('setup.tagline')}</p>
        <div className="num mt-4 [@media(max-height:520px)]:hidden">
          <Badge>{app.brand.display}</Badge>
        </div>
      </div>
      <h2 className="font-medium">{t('setup.language')}</h2>
      <p className="mt-0.5 mb-3 text-[13px] text-mute">{t('setup.languageHint')}</p>
      <Choices
        label={t('setup.language')}
        value={lang}
        onChange={(v) => void setLang(v)}
        // Each one in its own language, so that anyone can recognize theirs.
        options={LANGUAGES.map((l) => ({ value: l.id, title: <span className="text-[17px] leading-8">{l.name}</span>, lang: l.id }))}
      />
    </div>
  )
}

/** A window in miniature, with the colors of the theme itself. */
function Miniature({ theme }: { theme: Theme }) {
  const line = (w: string) => <span className={`h-1 rounded-full bg-fill/60 ${w}`} />
  return (
    <span data-theme={theme} aria-hidden className="flex h-[92px] w-full overflow-hidden rounded-lg border border-line bg-canvas">
      <span className="flex w-1/4 flex-col gap-2 border-r border-line bg-chrome p-2.5">
        {line('w-3/4')}
        {line('w-full')}
        {line('w-2/3')}
      </span>
      <span className="grid flex-1 grid-cols-3 gap-2 p-2.5">
        <span className="card-surface col-span-2 flex flex-col justify-end gap-1.5 !rounded-md p-2">
          {line('w-1/2')}
          {line('w-4/5')}
        </span>
        <span className="card-surface !rounded-md" />
        <span className="card-surface !rounded-md" />
        <span className="card-surface col-span-2 !rounded-md" />
      </span>
    </span>
  )
}

export function Look({ app }: StepProps) {
  const { t, rich } = useI18n()
  const theme = useTheme()
  const { mode, on, other, busy, set } = useAutostart()
  return (
    <>
      <Title hint={t('setup.lookHint')}>{t('setup.look')}</Title>
      <Choices
        label={t('settings.theme')}
        value={theme}
        onChange={(v) => v !== theme && void toggleTheme()}
        options={[
          { value: 'dark', title: t('settings.dark'), picture: <Miniature theme="dark" /> },
          { value: 'light', title: t('settings.light'), picture: <Miniature theme="light" /> },
        ]}
      />
      <h2 className="mt-6 mb-3 font-medium">{t('setup.closing')}</h2>
      <Choices
        label={t('setup.closing')}
        value={app.config.closeToTray ? 'tray' : 'exit'}
        onChange={(v) => void setConfig({ closeToTray: v === 'tray' })}
        options={[
          { value: 'tray', title: t('setup.toTray'), hint: t('setup.toTrayHint'), badge: t('setup.recommended') },
          { value: 'exit', title: t('setup.exit'), hint: t('setup.exitHint') },
        ]}
      />
      <div className="mt-6">
        <SettingRow title={t('setup.autostart')} hint={other ? (other.exists ? rich('settings.otherCopy', { path: <span className="wrap-anywhere">{other.path}</span> }) : t('settings.moved')) : t('setup.autostartHint')}>
          {/* Taking the place of another copy keeps the way in which Windows opened it. */}
          <Toggle label={t('setup.autostart')} checked={on} disabled={busy} onChange={(v) => void set(v ? (other ? mode : 'normal') : 'off')} />
        </SettingRow>
      </div>
    </>
  )
}

const TIERS = [
  { value: 85, label: '80+ Bronze ~85%' },
  { value: 90, label: '80+ Gold ~90%' },
  { value: 92, label: '80+ Platinum ~92%' },
]

export function Readings({ app }: StepProps) {
  const { t, rich } = useI18n()
  const c = app.config
  return (
    <>
      <Title hint={t('setup.readingsHint')}>{t('setup.readings')}</Title>
      <SettingRow title={t('settings.temperature')}>
        <Segmented label={t('settings.temperature')} options={TEMP_UNITS} value={c.temperatureUnit} onChange={(v) => void setConfig({ temperatureUnit: v })} />
      </SettingRow>
      <SettingRow title={t('settings.currency')}>
        <Segmented label={t('settings.currency')} options={CURRENCIES} value={c.currency} onChange={(v) => void setConfig({ currency: v })} />
      </SettingRow>
      <SettingRow title={t('setup.price')} hint={t('setup.priceHint')}>
        <NumberInput label={t('setup.price')} value={c.kwhPrice} min={0.01} max={10} digits={3} pad={2} unit={`${currencySign()}/kWh`} width="w-36" onCommit={(v) => void setConfig({ kwhPrice: v })} />
      </SettingRow>
      <SettingRow title={rich('energy.psu', { psu: <Term k="PSU">{t('energy.psuWord')}</Term> })} hint={t('setup.psuHint')}>
        <Segmented label={t('energy.psuLabel')} options={TIERS} value={c.psuEfficiency} onChange={(v) => void setConfig({ psuEfficiency: v })} />
      </SettingRow>
      <SettingRow title={t('setup.recorder')} hint={t('setup.recorderHint')}>
        <Toggle label={t('setup.recorder')} checked={c.blackboxEnabled} onChange={(v) => void setConfig({ blackboxEnabled: v })} />
      </SettingRow>
      <SettingRow title={t('setup.pace')} hint={t('setup.paceHint')}>
        <Segmented
          label={t('setup.pace')}
          options={[
            { value: 1000, label: t('setup.balanced') },
            { value: 2000, label: t('setup.light') },
          ]}
          value={c.intervalMs}
          onChange={(v) => void setConfig({ intervalMs: v })}
        />
      </SettingRow>
    </>
  )
}

function Mark({ children, unlocked }: { children: ReactNode; unlocked: boolean }) {
  const Icon = unlocked ? Check : Plus
  return (
    <li className="flex items-start gap-2.5">
      <Icon size={15} strokeWidth={2} className={unlocked ? 'mt-[3px] shrink-0 text-ok-2' : 'mt-[3px] shrink-0 text-mute'} aria-hidden />
      <span>{children}</span>
    </li>
  )
}

export function Mode({ app }: StepProps) {
  const { t, rich } = useI18n()
  const [restarting, setRestarting] = useState(false)
  const restart = async () => {
    setRestarting(true)
    await elevate(AFTER_MODE)
    // Only gets here if the person refused the Windows prompt.
    setRestarting(false)
  }
  return (
    <>
      <Title hint={t('setup.modeHint')}>{t('setup.mode')}</Title>
      <div className="grid flex-1 grid-cols-2 content-start gap-3">
        <Card eyebrow={t('setup.standardNow')} title={t('setup.standard')}>
          <ul className="flex flex-col gap-2.5">
            <Mark unlocked>{t('setup.standard1')}</Mark>
            <Mark unlocked>{t('setup.standard2')}</Mark>
            <Mark unlocked>{t('setup.standard3')}</Mark>
            <Mark unlocked>{t('setup.standard4')}</Mark>
            <Mark unlocked>{t('setup.standard5')}</Mark>
          </ul>
        </Card>
        <Card eyebrow={t('setup.fullAdds')} title={t('setup.full')}>
          <ul className="flex flex-col gap-2.5">
            <Mark unlocked={app.elevated}>{rich('setup.full1', { vrm: <Term k="VRM" /> })}</Mark>
            <Mark unlocked={app.elevated}>{t('setup.full2')}</Mark>
            <Mark unlocked={app.elevated}>{rich('setup.full3', { hags: <Term k="HAGS" /> })}</Mark>
            <Mark unlocked={app.elevated}>{t('setup.full4')}</Mark>
            <Mark unlocked={app.elevated}>{t('setup.full5')}</Mark>
          </ul>
        </Card>
      </div>
      {app.elevated ? (
        <div className="mt-5 flex items-center gap-3">
          <Badge tone="ok" icon={ShieldCheck}>
            {t('setup.fullActive')}
          </Badge>
          <span className="text-[13px] text-mute">{t('setup.fullActiveHint')}</span>
        </div>
      ) : (
        <div className="mt-5">
          <Note
            icon={ShieldCheck}
            action={
              <Button busy={restarting} onClick={() => void restart()}>
                {t('setup.restart')}
              </Button>
            }
          >
            {t('setup.restartHint')}
          </Note>
        </div>
      )}
      <div className="mt-5">
        <AlwaysAdmin app={app} />
      </div>
    </>
  )
}

export function Components() {
  const { t } = useI18n()
  return (
    <>
      <Title hint={t('setup.componentsHint')}>{t('setup.components')}</Title>
      <Suspense fallback={<Loading />}>
        <ComponentsList />
      </Suspense>
    </>
  )
}

export function Finish({ app, audit, onAudit }: StepProps) {
  const { t, lang } = useI18n()
  const theme = useTheme()
  const start = useAutostart()
  const c = app.config
  const components = useApi('components.status').data
  const sum = components && summary(components.items)
  return (
    <>
      <Title hint={t('setup.readyHint')}>{t('setup.ready')}</Title>
      <KV
        rows={[
          [t('settings.language'), LANGUAGES.find((l) => l.id === lang)?.name],
          [t('settings.theme'), theme === 'dark' ? t('settings.dark') : t('settings.light')],
          [t('setup.closing'), c.closeToTray ? t('setup.toTrayShort') : t('setup.exitShort')],
          [t('restore.autostart'), start.on ? t('settings.yes') : t('settings.no')],
          [t('settings.temperature'), tempUnit()],
          [t('setup.energy'), t('setup.energyLine', { price: money(c.kwhPrice), psu: num(c.psuEfficiency) })],
          [t('setup.recorder'), c.blackboxEnabled ? t('setup.recorderLine', { s: num(c.intervalMs / 1000, 1, 0) }) : t('setup.recorderOff')],
          [t('settings.mode'), app.elevated ? t('settings.fullMode') : t('settings.standardMode')],
          [t('settings.alwaysAdmin'), c.always_admin ? t('settings.yes') : t('settings.no')],
          [t('comp.title'), components?.running ? t('comp.state.installing') : sum && t('comp.count', { n: sum.installed, total: sum.total })],
        ]}
      />
      <label className="mt-6 flex items-start gap-3 rounded-xl border border-line p-4">
        <span className="mt-0.5 flex">
          <Checkbox label={t('setup.audit')} checked={audit} onChange={onAudit} />
        </span>
        <span>
          <span className="block font-medium">{t('setup.audit')}</span>
          <span className="block text-[13px] text-mute">{t('setup.auditHint')}</span>
        </span>
      </label>
    </>
  )
}
