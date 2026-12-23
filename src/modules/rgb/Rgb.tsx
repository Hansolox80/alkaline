import {
  AudioLines,
  Box,
  ChevronDown,
  CircuitBoard,
  Copy,
  Fan,
  FolderOpen,
  Gamepad2,
  Headphones,
  Keyboard,
  Lamp,
  Laptop,
  Lightbulb,
  MemoryStick,
  Microchip,
  Monitor,
  Mouse,
  RefreshCw,
  Trash2,
  Undo2,
  type LucideIcon,
} from 'lucide-react'
import { useState } from 'react'
import { Badge, Button, Card, cn, Empty, IconButton, Modal, Note, NumberInput, Page, Resolve, SettingRow, TextInput, Toggle } from '@/components/ui'
import { useI18n, type PlainKey } from '@/i18n'
import { copy } from '@/lib/copy'
import { openExternal } from '@/lib/app'
import { fail } from '@/lib/fail'
import { list, time } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { toast } from '@/lib/toast'
import type { RgbComponent, RgbEffect, RgbLook, RgbSource, RgbSourceInfo, RgbStatus } from '@/types/ipc'
import { FIRST, isAnimated, LookEditor } from './LookEditor'

const NAMES: Record<RgbSource, string> = { openrgb: 'OpenRGB', icue: 'Corsair iCUE', chroma: 'Razer Chroma' }
const SITES: Record<RgbSource, string> = { openrgb: 'https://openrgb.org', icue: 'https://www.corsair.com/icue', chroma: 'https://www.razer.com/synapse-new' }
const ABOUT: Record<RgbSource, PlainKey> = {
  openrgb: 'rgb.aboutOpenrgb',
  icue: 'rgb.aboutIcue',
  chroma: 'rgb.aboutChroma',
}
const ICONS: Record<string, LucideIcon> = {
  motherboard: CircuitBoard,
  ram: MemoryStick,
  gpu: Microchip,
  cooler: Fan,
  case: Box,
  keyboard: Keyboard,
  keypad: Keyboard,
  mouse: Mouse,
  headset: Headphones,
  gamepad: Gamepad2,
  speaker: AudioLines,
  laptop: Laptop,
  monitor: Monitor,
  light: Lamp,
}

/** Runs a command and shows the new state. Returns `false` if it failed or was canceled. */
type Run = (work: () => Promise<RgbStatus | null>, done?: string) => Promise<boolean>

export default function RgbPage() {
  const { t } = useI18n()
  const q = useApi('rgb.status', undefined, { every: 1000 })
  const { refresh } = q
  const [busy, setBusy] = useState(false)
  const run: Run = async (work, done) => {
    try {
      const status = await work()
      // The query discards answers older than the change.
      await refresh()
      if (status && done) toast.ok(done)
      return status !== null
    } catch (e) {
      fail(e)
      return false
    }
  }
  const turn = async (on: boolean) => {
    setBusy(true)
    await run(() => api('rgb.enable', { on }), on ? undefined : t('rgb.returned'))
    setBusy(false)
  }
  return (
    <Page
      title={t('rgb.title')}
      subtitle={t('rgb.subtitle')}
      action={
        q.data &&
        (q.data.on ? (
          <Button icon={Undo2} busy={busy} onClick={() => void turn(false)}>
            {t('rgb.giveBack')}
          </Button>
        ) : (
          <Button variant="primary" icon={Lightbulb} busy={busy} onClick={() => void turn(true)}>
            {t('rgb.takeControl')}
          </Button>
        ))
      }
    >
      <Resolve q={q}>{(s) => <Body s={s} run={run} />}</Resolve>
    </Page>
  )
}

function Body({ s, run }: { s: RgbStatus; run: Run }) {
  const { t } = useI18n()
  const active = s.components.filter((c) => c.choice).length
  const missing = s.sources.every((x) => x.program === 'missing' && !x.serving)
  return (
    <>
      {s.held && <Note icon={Gamepad2}>{t('rgb.held')}</Note>}
      {s.rivals.length > 0 &&
        (s.components.length > 0 ? (
          <Note tone="warn">
            {t('rgb.rivalsToo', { names: list(s.rivals.map((r) => r.name)), n: s.rivals.length })}
          </Note>
        ) : (
          <Note>
            {t('rgb.rivalsOnly', { names: list(s.rivals.map((r) => `${r.name} (${r.controls})`)), n: s.rivals.length })}
          </Note>
        ))}
      <div className="grid items-start gap-5 xl:grid-cols-[minmax(0,1.35fr)_minmax(0,1fr)]">
        <Card
          title={t('rgb.programs')}
          subtitle={!s.on ? t('rgb.onlyConnects') : s.components.length ? t('rgb.summary', { n: s.components.length, active }) : t('rgb.noneYet')}
          action={s.on && <IconButton icon={RefreshCw} label={t('library.again')} onClick={() => void run(() => api('rgb.refresh'))} />}
        >
          {s.sources.map((x) => (
            <Source key={x.id} x={x} s={s} run={run} />
          ))}
        </Card>
        <Card title={t('rgb.settings')}>
          <SettingRow title={t('rgb.keep')} hint={t('rgb.keepHint')}>
            <Toggle label={t('rgb.keep')} checked={s.restoreOnStart} onChange={(on) => void run(() => api('rgb.config', { restoreOnStart: on }))} />
          </SettingRow>
          <SettingRow title={t('rgb.native')} hint={t('rgb.nativeHint')}>
            <Toggle label={t('rgb.native')} checked={s.hardware} onChange={(on) => void run(() => api('rgb.config', { hardware: on }))} />
          </SettingRow>
          <SettingRow title={t('rgb.port')} hint={t('rgb.portHint')}>
            <NumberInput label={t('rgb.port')} min={1024} max={65535} value={s.port} onCommit={(port) => void run(() => api('rgb.config', { port }))} />
          </SettingRow>
        </Card>
      </div>
      {s.on && s.components.length === 0 && (
        <Card>
          <Empty icon={Lightbulb} title={t('rgb.none')}>
            {missing ? t('rgb.noneMissing') : t('rgb.noneClosed')}
          </Empty>
        </Card>
      )}
      {s.components.length > 0 && (
        <>
          <div className="grid items-start gap-5 xl:grid-cols-2">
            <All s={s} run={run} />
            <Presets s={s} run={run} />
          </div>
          <div className="grid items-start gap-5 xl:grid-cols-2">
            {s.components.map((c) => (
              <Component key={c.key} c={c} s={s} run={run} />
            ))}
          </div>
        </>
      )}
      <Console s={s} />
    </>
  )
}

function Source({ x, s, run }: { x: RgbSourceInfo; s: RgbStatus; run: Run }) {
  const { t } = useI18n()
  const n = s.components.filter((c) => c.source === x.id).length
  const [text, badge] = ((): [string, { tone: 'ok' | 'warn' | 'neutral'; label: string }] => {
    if (x.state === 'connected') return [[x.version, t('rgb.components', { n })].filter(Boolean).join(' · '), { tone: 'ok', label: t('rgb.connected') }]
    if (x.state === 'failed') return [x.error ?? t('rgb.failed'), { tone: 'warn', label: t('rgb.noConnection') }]
    if (x.serving) return [s.on ? t('rgb.connecting') : t('rgb.ready'), { tone: 'neutral', label: t('rgb.isOpen') }]
    if (x.program === 'open') return [x.id === 'openrgb' ? t('rgb.noServer') : t('rgb.notAnswering'), { tone: 'warn', label: t('rgb.serverOff') }]
    if (x.program === 'installed') return [t('rgb.closed'), { tone: 'neutral', label: t('drivers.installed') }]
    return [t(ABOUT[x.id]), { tone: 'neutral', label: t('rgb.notFound') }]
  })()
  const open = async () => {
    try {
      await api('rgb.open', { source: x.id })
      toast.info(t('rgb.opening', { name: NAMES[x.id] }))
    } catch (e) {
      fail(e)
    }
  }
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-2 border-b border-line-soft py-3 first:pt-0 last:border-0 last:pb-0">
      <div className="min-w-48 flex-1">
        <div className="flex items-center gap-2.5 font-medium">
          {NAMES[x.id]}
          <Badge tone={badge.tone}>{badge.label}</Badge>
        </div>
        <p className="mt-0.5 text-[13px] text-mute">{text}</p>
      </div>
      {!x.serving && x.program === 'installed' && (
        <Button size="sm" onClick={() => void open()}>
          {x.id === 'openrgb' ? t('rgb.openServer') : t('common.open')}
        </Button>
      )}
      {x.program === 'missing' && !x.serving && (
        <div className="flex gap-2">
          {x.id === 'openrgb' && (
            <Button size="sm" icon={FolderOpen} onClick={() => void run(() => api('rgb.choose'))}>
              {t('rgb.haveIt')}
            </Button>
          )}
          <Button size="sm" onClick={() => void openExternal(SITES[x.id])}>
            {t('rgb.site')}
          </Button>
        </div>
      )}
    </div>
  )
}

/** A component that stores every change only accepts still colors or its own effects. */
const accepts = (c: RgbComponent) => (c.ability === 'per_led' || c.ability === 'single' ? undefined : (e: RgbEffect) => c.native.includes(e) || (c.ability === 'slow' && !isAnimated(e)))

function Unread({ look, s }: { look: RgbLook | null | undefined; s: RgbStatus }) {
  const { t } = useI18n()
  const missing = (look?.effect === 'cpu_temp' && !s.readings.cpuTemp) || (look?.effect === 'gpu_temp' && !s.readings.gpuTemp)
  if (!missing) return null
  return <p className="mt-3 text-[13px] text-warn">{t('rgb.unread')}</p>
}

function All({ s, run }: { s: RgbStatus; run: Run }) {
  const { t } = useI18n()
  const [look, setLook] = useState<RgbLook>(() => s.components.find((c) => c.choice)?.choice?.look ?? FIRST)
  const [busy, setBusy] = useState(false)
  const apply = async () => {
    const skipped = s.components.filter((c) => accepts(c)?.(look.effect) === false).map((c) => c.name)
    setBusy(true)
    const ok = await run(() => api('rgb.set', { look }))
    setBusy(false)
    if (ok && skipped.length) toast.info(t('rgb.skipped', { list: skipped.join(', ') }))
  }
  return (
    <Card
      title={t('rgb.all')}
      action={
        <Button size="sm" busy={busy} onClick={() => void apply()}>
          {t('rgb.applyAll')}
        </Button>
      }
    >
      <LookEditor label={t('rgb.allLower')} look={look} onChange={(l) => l && setLook(l)} />
      <Unread look={look} s={s} />
    </Card>
  )
}

function Presets({ s, run }: { s: RgbStatus; run: Run }) {
  const { t } = useI18n()
  const [name, setName] = useState('')
  const [asking, setAsking] = useState(false)
  const save = async () => {
    if (!(await run(() => api('rgb.savePreset', { name }), t('rgb.presetSaved')))) return
    setAsking(false)
    setName('')
  }
  return (
    <Card
      title={t('rgb.presets')}
      subtitle={t('rgb.presetsHint')}
      action={
        <Button size="sm" disabled={!s.components.some((c) => c.choice)} onClick={() => setAsking(true)}>
          {t('rgb.saveCurrent')}
        </Button>
      }
    >
      {s.presets.length === 0 && <p className="text-[13px] text-mute">{t('rgb.noPresets')}</p>}
      {s.presets.map((p) => (
        <div key={p.id} className="flex items-center gap-3 border-b border-line-soft py-2 first:pt-0 last:border-0 last:pb-0">
          <span className="min-w-0 flex-1 truncate">
            {p.name} <span className="text-[13px] text-mute">· {t('rgb.components', { n: p.components })}</span>
          </span>
          {p.current ? (
            <Badge tone="ok">{t('rgb.inUse')}</Badge>
          ) : (
            <Button size="sm" onClick={() => void run(() => api('rgb.applyPreset', { id: p.id }))}>
              {t('common.apply')}
            </Button>
          )}
          <IconButton icon={Trash2} label={t('common.deleteName', { name: p.name })} onClick={() => void run(() => api('rgb.deletePreset', { id: p.id }))} />
        </div>
      ))}
      {asking && (
        <Modal
          title={t('rgb.savePreset')}
          onClose={() => setAsking(false)}
          footer={
            <>
              <Button onClick={() => setAsking(false)}>{t('common.cancel')}</Button>
              <Button variant="primary" disabled={!name.trim()} onClick={() => void save()}>
                {t('common.save')}
              </Button>
            </>
          }
        >
          <TextInput autoFocus aria-label={t('common.name')} placeholder={t('rgb.presetName')} maxLength={40} className="w-full" value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && name.trim() && void save()} />
        </Modal>
      )}
    </Card>
  )
}

function Component({ c, s, run }: { c: RgbComponent; s: RgbStatus; run: Run }) {
  const { t } = useI18n()
  const [zones, setZones] = useState(false)
  const Icon = ICONS[c.kind] ?? Lightbulb
  const leds = c.zones.reduce((n, z) => n + z.leds, 0)
  const set = (look: RgbLook | null, zone?: number) => void run(() => api('rgb.set', { key: c.key, ...(zone !== undefined && { zone }), ...(look && { look }) }))
  const hasZones = c.ability === 'per_led' && (c.zones.length > 1 || c.zones.some((z) => z.min !== z.max))
  return (
    <Card>
      <div className="mb-4 flex items-center gap-3.5">
        <span className="relative grid size-10 shrink-0 place-items-center rounded-xl border border-line bg-track text-mute">
          <Icon size={19} strokeWidth={1.7} aria-hidden />
          {c.now && <span className="absolute -right-1 -bottom-1 size-3.5 rounded-full border-2 border-(--card-bottom)" style={{ background: c.now }} data-tip={t('rgb.sentNow')} />}
        </span>
        <div className="min-w-0 flex-1">
          <h2 className="truncate text-[15px] leading-6 font-semibold">{c.name}</h2>
          <p className="truncate text-[13px] text-mute">{[NAMES[c.source], c.vendor !== c.name && c.vendor, t('rgb.leds', { n: leds })].filter(Boolean).join(' · ')}</p>
        </div>
        {c.choice && (
          <Button size="sm" icon={Undo2} onClick={() => set(null)}>
            {t('rgb.release')}
          </Button>
        )}
      </div>
      {c.ability === 'none' && c.native.length === 0 ? (
        <p className="text-[13px] text-mute">{t('rgb.unsupported')}</p>
      ) : (
        <LookEditor label={c.name} none={t('rgb.original')} look={c.choice?.look ?? null} allowed={accepts(c)} onChange={(l) => set(l)} />
      )}
      <Unread look={c.choice?.look} s={s} />
      {c.ability === 'slow' && <p className="mt-3 text-[13px] text-mute">{t('rgb.slow')}</p>}
      {c.error && <p className="mt-3 text-[13px] text-warn">{c.error}</p>}
      {hasZones && (
        <div className="mt-4 border-t border-line-soft pt-3">
          <button type="button" aria-expanded={zones} onClick={() => setZones(!zones)} className="flex items-center gap-1.5 text-[13px] text-mute hover:text-ink">
            <ChevronDown size={15} className={cn('transition-transform', zones && 'rotate-180')} aria-hidden />
            {t('rgb.zones', { n: c.zones.length })}
          </button>
          {zones &&
            c.zones.map((z, i) => (
              <div key={i} className="mt-4">
                <div className="mb-2 flex items-center justify-between gap-3">
                  <span className="truncate font-medium">{z.name}</span>
                  {z.min !== z.max ? (
                    <NumberInput label={t('rgb.ledsIn', { name: z.name })} unit="LEDs" min={z.min} max={z.max} value={z.leds} onCommit={(n) => void run(() => api('rgb.resize', { key: c.key, zone: i, leds: n }))} />
                  ) : (
                    <span className="num text-[13px] text-mute">{t('rgb.leds', { n: z.leds })}</span>
                  )}
                </div>
                {z.leds > 0 ? <LookEditor label={z.name} none={t('rgb.sameAsComponent')} look={c.choice?.zones[i] ?? null} onChange={(l) => set(l, i)} /> : <p className="text-[13px] text-mute">{t('rgb.howManyLeds')}</p>}
              </div>
            ))}
        </div>
      )}
    </Card>
  )
}

function Console({ s }: { s: RgbStatus }) {
  const { t } = useI18n()
  const [open, setOpen] = useState(false)
  const q = useApi('rgb.console', undefined, { every: 1000, enabled: open })
  const lines = q.data ?? []
  const copyAll = () => {
    const parts = s.components.map((c) => [`${NAMES[c.source]}: ${c.name}`, ...c.info.map(([k, v]) => `  ${k}: ${v}`)].join('\n'))
    const log = lines.map((l) => `${time(l.ts)}  ${NAMES[l.source]}  ${l.text}`)
    void copy([...parts, '', ...log].join('\n'), t('rgb.copied'))
  }
  return (
    <Card>
      <div className="flex items-center justify-between gap-4">
        <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="flex items-center gap-2 text-[15px] font-semibold">
          <ChevronDown size={17} className={cn('text-mute transition-transform', open && 'rotate-180')} aria-hidden />
          {t('rgb.console')}
        </button>
        {open && (
          <div className="flex gap-2">
            <Button size="sm" icon={Copy} disabled={lines.length === 0} onClick={copyAll}>
              {t('rgb.copy')}
            </Button>
            <Button size="sm" onClick={() => void api('rgb.clearConsole').then(q.refresh, fail)}>
              {t('rgb.clear')}
            </Button>
          </div>
        )}
      </div>
      {open && (
        <>
          {s.components.length > 0 && (
            <div className="mt-4 grid gap-x-8 gap-y-3 text-[12.5px] lg:grid-cols-2">
              {s.components.map((c) => (
                <div key={c.key} className="min-w-0">
                  <div className="font-medium">{c.name}</div>
                  {c.info.map(([k, v]) => (
                    <div key={k} className="truncate text-mute" data-tip={v.length > 60 ? v : undefined}>
                      {k}: <span className="selectable text-ink">{v}</span>
                    </div>
                  ))}
                </div>
              ))}
            </div>
          )}
          <div className="selectable mt-4 max-h-72 overflow-auto rounded-lg border border-line bg-track p-3 font-mono text-[12px] leading-5">
            {lines.length === 0 && <span className="text-mute">{t('rgb.noTalk')}</span>}
            {[...lines].reverse().map((l) => (
              <div key={l.seq}>
                <span className="text-mute">
                  {time(l.ts)} {NAMES[l.source]}
                </span>{' '}
                {l.text}
              </div>
            ))}
          </div>
          {s.on && <p className="num mt-2 text-[12.5px] text-mute">{t('rgb.frames', { n: s.fps })}</p>}
        </>
      )}
    </Card>
  )
}
