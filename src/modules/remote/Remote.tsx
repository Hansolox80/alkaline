import { Copy, KeyRound, LocateFixed, PictureInPicture2, ShieldAlert, Smartphone } from 'lucide-react'
import { useState } from 'react'
import { Badge, Button, Card, IconButton, Note, NumberInput, Page, Resolve, Segmented, Select, SettingRow, Slider, Toggle } from '@/components/ui'
import { labeled, useI18n, type PlainKey } from '@/i18n'
import { copy } from '@/lib/copy'
import { useApp } from '@/lib/app'
import { fail } from '@/lib/fail'
import { num, pct, time } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import { toast } from '@/lib/toast'
import type { RemoteStatus, WidgetStatus } from '@/types/ipc'

export default function RemotePage() {
  const { t } = useI18n()
  const remote = useApi('remote.status', undefined, { every: 1500 })
  const widget = useApi('widget.status', undefined, { every: 1500 })
  return (
    <Page title={t('remote.title')} subtitle={t('remote.subtitle')}>
      <div className="grid items-start gap-5 xl:grid-cols-[minmax(0,1.2fr)_minmax(0,1fr)]">
        <Resolve q={remote}>{(s) => <Phone s={s.phone} run={runner(remote.refresh)} />}</Resolve>
        <div className="flex min-w-0 flex-col gap-5">
          <Resolve q={widget}>{(s) => <Widget s={s} run={runner(widget.refresh)} />}</Resolve>
          {remote.data && <Display s={remote.data.display} run={runner(remote.refresh)} />}
        </div>
      </div>
    </Page>
  )
}

/** Runs a command and refreshes the screen. The query discards answers older than the change. */
type Run = (work: () => Promise<unknown>, done?: string) => Promise<void>

const runner =
  (refresh: () => Promise<void>): Run =>
  async (work, done) => {
    try {
      await work()
      if (done) toast.ok(done)
    } catch (e) {
      fail(e)
    }
    await refresh()
  }

function Phone({ s, run }: { s: RemoteStatus['phone']; run: Run }) {
  const { t } = useI18n()
  const [busy, setBusy] = useState(false)
  const [chosen, setChosen] = useState('')
  const a = s.addresses.find((x) => x.name === chosen) ?? s.addresses[0]
  const turn = async (on: boolean) => {
    setBusy(true)
    await run(() => api('remote.enable', { on }))
    setBusy(false)
  }
  return (
    <Card title={t('remote.phone')} subtitle={t('remote.phoneHint')} action={<Toggle label={t('remote.phoneLabel')} checked={s.on} disabled={busy} onChange={(on) => void turn(on)} />}>
      {s.on && !a && <Note tone="warn">{t('remote.noLan')}</Note>}
      {s.on && a && (
        <>
          <Firewall state={s.firewall} run={run} />
          <div className="mt-4 flex flex-wrap items-start gap-6">
            {a.qr && (
              // White background in both themes: many cameras can't read an inverted code.
              <svg viewBox={`-4 -4 ${a.qr.size + 8} ${a.qr.size + 8}`} className="size-52 shrink-0 rounded-xl border border-line" role="img" aria-label={t('remote.qr')} shapeRendering="crispEdges">
                <rect x={-4} y={-4} width={a.qr.size + 8} height={a.qr.size + 8} fill="#fff" />
                <path d={a.qr.path} fill="#000" />
              </svg>
            )}
            <div className="min-w-56 flex-1">
              <ol className="flex list-decimal flex-col gap-1.5 pl-4 marker:text-mute">
                <li>{t('remote.step1')}</li>
                <li>{t('remote.step2')}</li>
              </ol>
              {s.addresses.length > 1 && (
                <div className="mt-4">
                  <Select label={t('remote.connection')} value={a.name} onChange={setChosen} options={s.addresses.map((x) => ({ value: x.name, label: x.name }))} className="w-full" />
                </div>
              )}
              <div className="mt-4 flex items-center gap-2 text-[13px]">
                <span className="num selectable min-w-0 truncate text-mute">{a.url.split('/#')[0]}</span>
                <IconButton icon={Copy} label={t('remote.copy')} onClick={() => void copy(a.url, t('remote.copied'))} />
              </div>
              <div className="mt-4">
                {s.clients.length === 0 ? (
                  <p className="text-[13px] text-mute">{t('remote.noDevices')}</p>
                ) : (
                  <ul className="flex flex-col gap-1.5 text-[13px]">
                    {s.clients.map((c) => (
                      <li key={c.id} className="flex items-center gap-2">
                        <Smartphone size={15} className="shrink-0 text-ok-2" aria-hidden />
                        <span className="font-medium">{c.device}</span>
                        <span className="num truncate text-mute">
                          {t('remote.since', { ip: c.ip, when: time(c.since) })}
                        </span>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            </div>
          </div>
        </>
      )}
      <div className="mt-4 border-t border-line-soft pt-1">
        <SettingRow title={t('remote.autoOn')} hint={t('remote.autoOnHint')}>
          <Toggle label={t('remote.autoOnLabel')} checked={s.restoreOnStart} onChange={(on) => void run(() => api('remote.config', { restoreOnStart: on }))} />
        </SettingRow>
        <SettingRow title={t('common.port')} hint={t('remote.portHint')}>
          <NumberInput label={t('remote.portLabel')} min={1024} max={65535} value={s.port} onCommit={(port) => void run(() => api('remote.config', { port }))} />
        </SettingRow>
        {s.on && (
          <SettingRow title={t('remote.renew')} hint={t('remote.renewHint')}>
            <Button size="sm" icon={KeyRound} onClick={() => void run(() => api('remote.renew'), t('remote.renewed'))}>
              {t('remote.change')}
            </Button>
          </SettingRow>
        )}
      </div>
    </Card>
  )
}

function Firewall({ state, run }: { state: RemoteStatus['phone']['firewall']; run: Run }) {
  const { t } = useI18n()
  const elevated = useApp()?.elevated ?? false
  if (state !== 'blocked' && state !== 'ask') return null
  return (
    <Note
      icon={ShieldAlert}
      tone={state === 'blocked' ? 'warn' : 'neutral'}
      action={
        elevated ? (
          <Button size="sm" onClick={() => void run(() => api('remote.allow'), t('remote.allowed'))}>
            {t('remote.allow')}
          </Button>
        ) : (
          <Button size="sm" onClick={() => void elevate()}>
            {t('common.restartAsAdmin')}
          </Button>
        )
      }
    >
      {state === 'blocked' ? t('remote.blocked') : t('remote.noRule')}
    </Note>
  )
}

const SIZES: { value: WidgetStatus['size']; label: PlainKey }[] = [
  { value: 'small', label: 'remote.small' },
  { value: 'medium', label: 'remote.medium' },
  { value: 'large', label: 'remote.large' },
]

function Widget({ s, run }: { s: WidgetStatus; run: Run }) {
  const { t } = useI18n()
  const [opacity, setOpacity] = useState<number | null>(null)
  const shown = opacity ?? Math.round(s.opacity * 100)
  const set = (args: Parameters<typeof api<'widget.config'>>[1]) => run(() => api('widget.config', args))
  const only = async () => {
    await run(() => api('widget.enable', { on: true }))
    await api('app.window', { action: 'tray' }).catch(fail)
  }
  return (
    <Card title={t('remote.widget')} subtitle={t('remote.widgetHint')} action={<Toggle label={t('remote.widget')} checked={s.on} onChange={(on) => void run(() => api('widget.enable', { on }))} />}>
      <SettingRow title={t('common.size')}>
        <Segmented label={t('remote.widgetSize')} options={labeled(SIZES)} value={s.size} onChange={(size) => void set({ size })} />
      </SettingRow>
      <SettingRow title={t('remote.opacity')}>
        <div className="flex w-52 items-center gap-3">
          <Slider
            label={t('remote.opacity')}
            min={30}
            max={100}
            value={shown}
            onChange={(v) => {
              setOpacity(v)
              void set({ opacity: v / 100 })
            }}
            onCommit={() => setOpacity(null)}
          />
          <span className="num w-10 text-right text-[13px]">{pct(shown)}</span>
        </div>
      </SettingRow>
      <SettingRow title={t('remote.onTop')} hint={t('remote.onTopHint')}>
        <Toggle label={t('remote.onTopLabel')} checked={s.alwaysOnTop} onChange={(alwaysOnTop) => void set({ alwaysOnTop })} />
      </SettingRow>
      <SettingRow title={t('remote.openWith')}>
        <Toggle label={t('remote.openWithLabel')} checked={s.restoreOnStart} onChange={(restoreOnStart) => void set({ restoreOnStart })} />
      </SettingRow>
      <div className="mt-3 flex flex-wrap items-center gap-2">
        <Button size="sm" icon={PictureInPicture2} onClick={() => void only()}>
          {t('remote.onlyWidget')}
        </Button>
        {s.on && (
          <Button size="sm" variant="ghost" icon={LocateFixed} onClick={() => void set({ recenter: true })}>
            {t('remote.toCorner')}
          </Button>
        )}
      </div>
      <p className="mt-3 text-[13px] text-mute">{t('remote.widgetHelp')}</p>
    </Card>
  )
}

/** Keys of the line sent to the display, in the order they come out. */
const KEYS: [string, PlainKey][] = [
  ['c, ct', 'remote.keyCpu'],
  ['g, gt', 'remote.keyGpu'],
  ['r, v', 'remote.keyMemory'],
  ['d, u', 'remote.keyNet'],
  ['f', 'remote.keyFps'],
]

function Display({ s, run }: { s: RemoteStatus['display']; run: Run }) {
  const { t } = useI18n()
  const set = (args: Parameters<typeof api<'remote.display'>>[1]) => void run(() => api('remote.display', args))
  // A port chosen before stays in the list even with the cable unplugged.
  const ports = s.port && !s.ports.some((p) => p.name === s.port) ? [...s.ports, { name: s.port, label: t('remote.unplugged') }] : s.ports
  const live = s.live
  return (
    <Card
      title={t('remote.display')}
      subtitle={t('remote.displayHint')}
      action={<Toggle label={t('remote.display')} checked={live !== null} disabled={!live && !s.port} onChange={(on) => set({ on })} />}
    >
      {ports.length === 0 ? (
        <p className="text-[13px] text-mute">{t('remote.noCom')}</p>
      ) : (
        <>
          <SettingRow title={t('common.port')}>
            <Select label={t('remote.comPort')} value={s.port} onChange={(port) => port && set({ port })} options={[...(s.port ? [] : [{ value: '', label: t('remote.choose') }]), ...ports.map((p) => ({ value: p.name, label: p.label ? `${p.name}, ${p.label}` : p.name }))]} className="max-w-56" />
          </SettingRow>
          <SettingRow title={t('common.speed')} hint={t('remote.baudHint')}>
            <Select label={t('remote.baud')} value={s.baud} onChange={(baud) => set({ baud })} options={s.bauds.map((b) => ({ value: b, label: String(b) }))} />
          </SettingRow>
        </>
      )}
      <SettingRow title={t('remote.autoOn')}>
        <Toggle label={t('remote.displayAuto')} checked={s.restoreOnStart} onChange={(restoreOnStart) => set({ restoreOnStart })} />
      </SettingRow>
      {live && (
        <div className="mt-3">
          {live.error ? (
            <Note tone="warn">{t('remote.retry', { why: live.error })}</Note>
          ) : (
            <>
              <div className="mb-2 flex items-center gap-2.5 text-[13px]">
                <Badge tone={live.connected ? 'ok' : 'neutral'}>{live.connected ? t('remote.sending') : t('remote.openingPort')}</Badge>
                {live.sent > 0 && <span className="num text-mute">{t('remote.lines', { n: live.sent })}</span>}
              </div>
              {live.last && <code className="selectable block overflow-x-auto rounded-lg border border-line bg-track px-3 py-2 font-mono text-[12px] whitespace-nowrap">{live.last}</code>}
            </>
          )}
        </div>
      )}
      <dl className="mt-4 grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1 border-t border-line-soft pt-3 text-[13px]">
        {KEYS.map(([k, v]) => (
          <div key={k} className="contents">
            <dt className="font-mono text-[12.5px]">{k}</dt>
            <dd className="text-mute">{t(v)}</dd>
          </div>
        ))}
      </dl>
      <p className="mt-2 text-[13px] text-mute">{t('remote.nullHint')}</p>
    </Card>
  )
}
