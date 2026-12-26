import { Eraser, ExternalLink, Gauge, HardDriveDownload, Lock, Undo2 } from 'lucide-react'
import { useEffect, useState, type ReactNode } from 'react'
import { Badge, Button, Card, Checkbox, cn, IconButton, Note, Resolve, Segmented, Select, Table, Td, Th, Toggle, Tr } from '@/components/ui'
import { useI18n } from '@/i18n'
import { openExternal, useApp } from '@/lib/app'
import { fail } from '@/lib/fail'
import { dateTime, diskSize, facts, mem, num } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import { toast } from '@/lib/toast'
import type { DnsStatus, DnsTiming, NetworkCard, TrimDrive, TrimJob, Undoable } from '@/types/ipc'
import type { ToolId } from './rows'
import { AdminLock } from './Tweak'

interface Props {
  /** What this screen changed is counted in the header. */
  onChange: () => Promise<void>
}

const VIEWS: Record<ToolId, (p: Props) => ReactNode> = { standby: Standby, trim: Trim, dns: Dns, cards: Cards, timer: Timer, services: Services, integrity: Integrity }

export function Tool({ id, onChange }: Props & { id: ToolId }) {
  const View = VIEWS[id]
  return (
    <div className="border-t border-line-soft pt-5 first:border-0 first:pt-0">
      <View onChange={onChange} />
    </div>
  )
}

/** Runs one thing at a time, and shows what went wrong. */
function useBusy() {
  const [busy, setBusy] = useState(false)
  const run = async (f: () => Promise<unknown>) => {
    setBusy(true)
    await f().catch(fail)
    setBusy(false)
  }
  return [busy, run] as const
}

/** In place of a button that only works in Full Mode. */
function AdminButton({ size, children }: { size?: 'sm'; children: ReactNode }) {
  const { t } = useI18n()
  return (
    <Button size={size} icon={Lock} tip={t('sensor.adminTip')} onClick={() => void elevate()}>
      {children}
    </Button>
  )
}

const useElevated = () => useApp()?.elevated ?? false

function Undo({ change, disabled, onUndo }: { change: Undoable; disabled: boolean; onUndo: (f: () => Promise<unknown>) => void }) {
  const { t } = useI18n()
  return <IconButton icon={Undo2} label={t('optimizer.undo', { when: dateTime(change.ts) })} disabled={disabled} onClick={() => onUndo(() => api('app.revert', { id: change.id }))} />
}

/* ───────────── Memory ───────────── */

function Standby() {
  const { t } = useI18n()
  const elevated = useElevated()
  const q = useApi('optimizer.memory', undefined, { every: 5000 })
  const [busy, run] = useBusy()
  const empty = () =>
    run(async () => {
      const r = await api('optimizer.emptyStandby')
      if (r.before && r.after) toast.ok(t('optimizer.standby.done', { before: mem(r.before.standby), after: mem(r.after.standby) }))
      await q.refresh()
    })
  return (
    <Card
      title={t('optimizer.tool.standby')}
      subtitle={t('optimizer.standby.about')}
      action={
        elevated ? (
          <Button icon={Eraser} busy={busy} disabled={!q.data?.now} onClick={() => void empty()}>
            {t('optimizer.standby.empty')}
          </Button>
        ) : (
          <AdminButton>{t('optimizer.standby.empty')}</AdminButton>
        )
      }
    >
      <Resolve q={q}>
        {(d) =>
          d.now ? (
            <p className="num text-[13.5px]">
              {t('optimizer.standby.now', { standby: mem(d.now.standby), free: mem(d.now.free), total: mem(d.total) })}
            </p>
          ) : (
            <p className="text-[13.5px] text-mute">{t('optimizer.standby.unknown')}</p>
          )
        }
      </Resolve>
    </Card>
  )
}

function Trim() {
  const { t } = useI18n()
  const elevated = useElevated()
  const [polling, setPolling] = useState(false)
  const q = useApi('optimizer.drives')
  const job = useApi('optimizer.trimJob', undefined, { every: polling ? 700 : undefined })
  const running = job.data?.running ?? false
  // `null` = every SSD, until the person chooses.
  const [chosen, setChosen] = useState<string[] | null>(null)
  const { refresh } = q
  useEffect(() => {
    setPolling(running)
    // The time of the last optimization changes when it ends.
    if (!running) void refresh()
  }, [running, refresh])
  const able = (q.data?.drives ?? []).filter((d) => !d.reason).map((d) => d.letter)
  const letters = (chosen ?? able).filter((l) => able.includes(l))
  const label = letters.length ? t('optimizer.trim.run', { n: letters.length }) : t('optimizer.trim.runNone')
  const start = async () => {
    try {
      await api('optimizer.trim', { letters })
      setPolling(true)
    } catch (e) {
      fail(e)
    }
  }
  return (
    <Card
      title={t('optimizer.tool.trim')}
      subtitle={t('optimizer.trim.about')}
      action={
        elevated ? (
          <Button icon={HardDriveDownload} busy={running} disabled={!letters.length} onClick={() => void start()}>
            {label}
          </Button>
        ) : (
          <AdminButton>{label}</AdminButton>
        )
      }
    >
      <Resolve q={q}>
        {(d) => (
          <>
            {!d.automatic && <Note tone="warn">{t('optimizer.trim.off')}</Note>}
            {d.weekly === false && <Note tone="warn">{t('optimizer.trim.notWeekly')}</Note>}
            <Table>
              <thead>
                <tr>
                  <Th className="w-8" />
                  <Th>{t('optimizer.trim.drive')}</Th>
                  <Th>{t('optimizer.trim.kind')}</Th>
                  <Th right>{t('optimizer.trim.last')}</Th>
                </tr>
              </thead>
              <tbody>
                {d.drives.map((x) => {
                  const now = job.data?.runs.find((r) => r.letter === x.letter)
                  return (
                    <Tr key={x.letter}>
                      <Td>
                        <Checkbox
                          label={x.letter}
                          checked={letters.includes(x.letter)}
                          disabled={x.reason !== null || running}
                          onChange={(on) => setChosen(on ? [...letters, x.letter] : letters.filter((l) => l !== x.letter))}
                        />
                      </Td>
                      <Td className="whitespace-nowrap">
                        <span className="font-medium">{x.letter}</span> <span className="text-mute">{facts([x.label, diskSize(x.total)])}</span>
                      </Td>
                      <Td grow className={now?.error ? 'text-warn' : 'text-mute'}>
                        {x.reason ?? now?.error ?? [t(`optimizer.media.${x.media}`), x.bus].filter(Boolean).join(' ')}
                      </Td>
                      <Td right className="num">
                        <TrimState d={x} now={now} running={running} />
                      </Td>
                    </Tr>
                  )
                })}
              </tbody>
            </Table>
          </>
        )}
      </Resolve>
    </Card>
  )
}

/** While it works, the step; afterwards, how it went; and otherwise the last time that Windows recorded. */
function TrimState({ d, now: r, running }: { d: TrimDrive; now: TrimJob['runs'][number] | undefined; running: boolean }) {
  const { t } = useI18n()
  if (r?.step === 'failed') return <span className="text-warn">{t('optimizer.trim.failed')}</span>
  if (r?.step === 'done') return <>{t('optimizer.trim.done', { n: num(Math.max(1, ((r.ended ?? 0) - (r.started ?? 0)) / 1000), 0) })}</>
  if (r && running) return <>{t(r.step === 'running' ? 'optimizer.trim.running' : 'optimizer.trim.waiting')}</>
  if (d.reason && d.last === null) return null
  return <>{d.last === null ? t('optimizer.trim.never') : dateTime(d.last)}</>
}

/* ───────────── Network ───────────── */

function Dns({ onChange }: Props) {
  const { t } = useI18n()
  const elevated = useElevated()
  const q = useApi('optimizer.dns')
  const [busy, run] = useBusy()
  const [times, setTimes] = useState<DnsTiming[] | null>(null)
  const change = (f: () => Promise<unknown>) =>
    void run(async () => {
      await f()
      await Promise.all([q.refresh(), onChange()])
    })
  return (
    <Card
      title={t('optimizer.tool.dns')}
      subtitle={t('optimizer.dns.about')}
      action={
        <>
          <Button icon={Eraser} disabled={busy} onClick={() => void run(async () => (await api('optimizer.flushDns'), toast.ok(t('optimizer.dns.flushed'))))}>
            {t('optimizer.dns.flush')}
          </Button>
          <Button icon={Gauge} disabled={busy || !q.data?.connection} onClick={() => void run(async () => setTimes(await api('optimizer.testDns')))}>
            {t('optimizer.dns.test')}
          </Button>
        </>
      }
    >
      <Resolve q={q}>
        {(d) => (
          <>
            <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
              <Segmented
                label={t('optimizer.tool.dns')}
                value={d.choice}
                onChange={(choice) => change(() => api('optimizer.setDns', { choice }))}
                options={d.options.map((o) => ({ value: o.id, label: o.name, tip: o.about, disabled: busy || !elevated || d.reason !== null }))}
              />
              {d.changed && elevated && <Undo change={d.changed} disabled={busy} onUndo={change} />}
              {!elevated && !d.reason && <AdminLock>{t('optimizer.needsAdmin')}</AdminLock>}
              {d.servers.length > 0 && <span className="num text-[13px] text-mute">{t('optimizer.dns.inUse', { name: d.connection ?? '', list: d.servers.slice(0, 2).join(', ') })}</span>}
            </div>
            <p className="mt-2 text-[13px] text-mute">{d.reason ?? d.options.find((o) => o.id === d.choice)?.about ?? t('optimizer.dns.other')}</p>
            {times && <DnsTimes d={d} times={times} />}
          </>
        )}
      </Resolve>
    </Card>
  )
}

function DnsTimes({ d, times }: { d: DnsStatus; times: DnsTiming[] }) {
  const { t } = useI18n()
  // The fastest first, and at the end whoever didn't answer.
  const rows = [...times].sort((a, b) => (a.ms ?? Infinity) - (b.ms ?? Infinity))
  return (
    <Table className="mt-4">
      <thead>
        <tr>
          <Th>{t('optimizer.dns.server')}</Th>
          <Th right>{t('optimizer.dns.time')}</Th>
          <Th right>{t('optimizer.dns.lost')}</Th>
        </tr>
      </thead>
      <tbody>
        {rows.map((x) => (
          <Tr key={`${x.id}`}>
            <Td grow>
              <span className="font-medium">{x.id === null ? t('optimizer.dns.current') : d.options.find((o) => o.id === x.id)?.name}</span> <span className="num text-mute">{x.server}</span>
            </Td>
            <Td right className="num">
              {x.ms === null ? <span className="text-mute">{t('optimizer.dns.silent')}</span> : `${num(x.ms, x.ms < 10 ? 1 : 0)} ms`}
            </Td>
            <Td right className="num text-mute">
              {t('optimizer.dns.lostOf', { lost: x.lost, asked: x.asked })}
            </Td>
          </Tr>
        ))}
      </tbody>
    </Table>
  )
}

function Cards({ onChange }: Props) {
  const { t } = useI18n()
  const elevated = useElevated()
  const q = useApi('optimizer.cards')
  const [busy, run] = useBusy()
  const set = (card: NetworkCard, options: string[], saving: boolean) =>
    run(async () => {
      await api('optimizer.setCard', { card: card.id, options, saving })
      toast.info(t('optimizer.finish'))
      await Promise.all([q.refresh(), onChange()])
    })
  return (
    <Card title={t('optimizer.tool.cards')} subtitle={t('optimizer.cards.about')}>
      <Resolve q={q}>
        {(all) =>
          all.length === 0 ? (
            <p className="text-[13.5px] text-mute">{t('optimizer.cards.none')}</p>
          ) : (
            <div className="flex flex-col gap-5">
              {all.map((c) => {
                const on = c.savings.filter((s) => s.on && !s.asleep).map((s) => s.id)
                return (
                  <div key={c.id}>
                    <div className="flex items-center justify-between gap-4">
                      <div className="min-w-0 truncate text-[13px]">
                        <span className="font-medium">{c.name}</span> {c.model !== c.name && <span className="text-mute">{c.model}</span>}
                      </div>
                      {elevated ? (
                        <Button size="sm" disabled={busy || !on.length} onClick={() => void set(c, on, false)}>
                          {t('optimizer.cards.allOff')}
                        </Button>
                      ) : (
                        <AdminButton size="sm">{t('optimizer.cards.allOff')}</AdminButton>
                      )}
                    </div>
                    <ul className="mt-2">
                      {c.savings.map((s) => (
                        <li key={s.id} className="flex items-center gap-5 border-b border-line-soft py-2.5 last:border-0">
                          <div className="min-w-0 flex-1">
                            <div className="truncate">{s.name}</div>
                            <p className="text-[13px] text-mute">{s.about}</p>
                          </div>
                          <Toggle label={`${c.name}: ${s.name}`} checked={s.on} disabled={busy || !elevated} onChange={(v) => void set(c, [s.id], v)} />
                        </li>
                      ))}
                    </ul>
                  </div>
                )
              })}
            </div>
          )
        }
      </Resolve>
    </Card>
  )
}

/* ───────────── Input ───────────── */

function Timer() {
  const { t } = useI18n()
  const q = useApi('optimizer.timer', undefined, { every: 2000 })
  const ms = (v: number) => num(v, 3, 0)
  return (
    <Card title={t('optimizer.tool.timer')} subtitle={t('optimizer.timer.about')}>
      <Resolve q={q}>
        {(d) =>
          d && (
            <p className="text-[13.5px]">
              <span className="num">{t('optimizer.timer.now', { now: ms(d.now), finest: ms(d.finest), coarsest: ms(d.coarsest) })}</span>{' '}
              <span className="text-mute">{t(d.held ? 'optimizer.timer.held' : 'optimizer.timer.free')}</span>
            </p>
          )
        }
      </Resolve>
    </Card>
  )
}

/* ───────────── Services ───────────── */

function Services({ onChange }: Props) {
  const { t } = useI18n()
  const elevated = useElevated()
  const q = useApi('optimizer.services')
  const [busy, run] = useBusy()
  const change = (f: () => Promise<unknown>) =>
    void run(async () => {
      await f()
      await Promise.all([q.refresh(), onChange()])
    })
  return (
    <Card
      title={t('optimizer.tool.services')}
      subtitle={t('optimizer.services.about')}
      action={!elevated && <AdminLock>{t('optimizer.needsAdmin')}</AdminLock>}
    >
      <Resolve q={q}>
        {(d) => (
            <ul>
              {d.services.map((s) => (
                <li key={s.name} className="flex items-center gap-5 border-b border-line-soft py-3 first:pt-0 last:border-0 last:pb-0">
                  <div className="min-w-0 flex-1">
                    <div className="flex min-h-6 min-w-0 items-center gap-2">
                      <span className="truncate font-medium" data-tip={s.name}>
                        {s.label}
                      </span>
                      {s.running && <Badge>{t('optimizer.services.running')}</Badge>}
                    </div>
                    <p className="mt-0.5 text-[13px] text-mute">{s.about}</p>
                    {s.keep && <p className="text-[13px] text-mute">{s.keep}</p>}
                  </div>
                  {s.changed && elevated && <Undo change={s.changed} disabled={busy} onUndo={change} />}
                  <Select
                    className="w-56"
                    label={s.label}
                    value={s.start}
                    disabled={busy || !elevated}
                    options={d.choices.filter((c) => c.id !== 'disabled' || !s.keep || s.start === 'disabled').map((c) => ({ value: c.id, label: c.name }))}
                    onChange={(start) => change(() => api('optimizer.setService', { name: s.name, start }))}
                  />
                </li>
              ))}
            </ul>
        )}
      </Resolve>
    </Card>
  )
}

/** Only shows how it is: a tool that turned this off would leave the PC open to whoever attacks through a driver. */
function Integrity() {
  const { t } = useI18n()
  const q = useApi('system.info')
  return (
    <Card
      title={t('optimizer.tool.integrity')}
      subtitle={t('optimizer.integrity.about')}
      action={
        <Button icon={ExternalLink} onClick={() => void openExternal('windowsdefender://coreisolation')}>
          {t('optimizer.integrity.open')}
        </Button>
      }
    >
      <Resolve q={q}>
        {({ os }) => (
          <dl className="grid max-w-md grid-cols-[1fr_auto] gap-x-8 gap-y-1.5 text-[13.5px]">
            {(
              [
                ['system.hvci', os.hvci],
                ['optimizer.integrity.vbs', os.vbs],
              ] as const
            ).map(([k, on]) => (
              <div key={k} className="contents">
                <dt className="text-mute">{t(k)}</dt>
                <dd className={cn(on === null && 'text-mute')}>{t(on === null ? 'optimizer.integrity.unknown' : on ? 'optimizer.on' : 'optimizer.off')}</dd>
              </div>
            ))}
          </dl>
        )}
      </Resolve>
    </Card>
  )
}
