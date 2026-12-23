import { Check, CircleHelp, Flame, Sparkles, Square, Undo2 } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { ApplyDialog } from '@/components/ApplyDialog'
import { Button, Card, Checkbox, Meter, Page, Resolve, SensorText, toneFor } from '@/components/ui'
import { useI18n, type PlainKey } from '@/i18n'
import { useApp } from '@/lib/app'
import { fail } from '@/lib/fail'
import { clock, dateTime, temp, timer, watts } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { useJob } from '@/lib/job'
import { primaryGpu, useSnapshot, val } from '@/lib/telemetry'
import { toast } from '@/lib/toast'
import type { AssistantStatus, AssistantStep, SensorValue } from '@/types/ipc'
import { applyWithGuard } from '../overview/audit'

const TITLES: Record<AssistantStep['group'], PlainKey> = {
  screen: 'newpc.screen',
  performance: 'newpc.performance',
  bios: 'newpc.bios',
  drivers: 'newpc.drivers',
  devices: 'newpc.devices',
  thermal: 'newpc.thermal',
}
/** What alkaline checks by itself on the left; what depends on the person on the right. */
const COLUMNS: AssistantStep['group'][][] = [
  ['screen', 'performance', 'bios', 'drivers'],
  ['devices', 'thermal'],
]

export default function NewPcPage() {
  const { t } = useI18n()
  const [force, setForce] = useState(false)
  const q = useApi('assistant.status', { force })
  const { refresh } = q
  // After any change the PC is read again, instead of using the last audit.
  const again = async () => {
    if (force) await refresh()
    else setForce(true)
  }
  return (
    <Page title={t('newpc.title')} subtitle={t('newpc.subtitle')} action={q.data && <Actions d={q.data} again={again} />}>
      <Resolve q={q} loading={t('newpc.checking')}>
        {(d) => <Body d={d} again={again} />}
      </Resolve>
    </Page>
  )
}

const canBatch = (s: AssistantStep) => s.state === 'todo' && s.action?.kind === 'fix' && s.action.target.startsWith('tweak:')

function Actions({ d, again }: { d: AssistantStatus; again: () => Promise<void> }) {
  const { t } = useI18n()
  const elevated = useApp()?.elevated ?? false
  const [open, setOpen] = useState(false)
  const [busy, setBusy] = useState(false)
  const all = d.steps.filter(canBatch)
  const list = all.filter((s) => elevated || !s.action!.needsAdmin)
  const undo = async () => {
    setBusy(true)
    try {
      const n = await api('assistant.undo')
      toast.ok(`${t('newpc.undone', { n })}.`)
    } catch (e) {
      fail(e)
    }
    await again()
    setBusy(false)
  }
  const apply = async () => {
    const r = await api('assistant.apply', { targets: list.map((s) => s.action!.target) })
    await again()
    if (r.failed.length) toast.error(r.failed.map((f) => f.message).join(' '))
    else toast.ok(r.needsReboot ? t('newpc.doneReboot') : t('newpc.done'))
  }
  return (
    <>
      {d.changes > 0 && (
        <Button icon={Undo2} busy={busy} onClick={() => void undo()}>
          {t('newpc.undo')}
        </Button>
      )}
      <Button variant="primary" icon={Sparkles} disabled={!list.length} onClick={() => setOpen(true)}>
        {list.length ? t('newpc.adjustAll', { n: list.length }) : t('newpc.nothingAuto')}
      </Button>
      {open && (
        <ApplyDialog
          title={t('newpc.adjustTitle')}
          confirm={t('newpc.adjust')}
          items={list.map((s) => ({ title: s.title, hint: s.action!.needsReboot ? t('newpc.whyReboot', { why: s.why }) : s.why }))}
          note={all.length > list.length ? t('newpc.adminLeftOut') : undefined}
          onApply={apply}
          onClose={() => setOpen(false)}
        />
      )}
    </>
  )
}

function Body({ d, again }: { d: AssistantStatus; again: () => Promise<void> }) {
  const { t } = useI18n()
  const known = d.steps.filter((s) => s.state !== 'unknown')
  const done = known.filter((s) => s.state === 'done').length
  return (
    <>
      <Card>
        <div className="flex flex-wrap items-center gap-x-8 gap-y-3">
          <div className="num text-[26px] leading-8 font-semibold tracking-[-0.02em]">
            {done} <span className="text-[15px] font-normal tracking-normal text-mute">{t('newpc.ofReady', { n: known.length })}</span>
          </div>
          <div className="min-w-60 flex-1">
            <Meter value={done} max={known.length} tone={done === known.length ? 'ok' : 'neutral'} label={t('newpc.ready')} />
          </div>
        </div>
      </Card>
      <div className="grid items-start gap-5 xl:grid-cols-2">
        {COLUMNS.map((column) => (
          <div key={column[0]} className="flex min-w-0 flex-col gap-5">
            {column.map((g) => {
              const steps = d.steps.filter((s) => s.group === g)
              if (!steps.length) return null
              return (
                <Card key={g} title={t(TITLES[g])}>
                  <ul>{steps.map((s) => (g === 'thermal' ? <Thermal key={s.id} s={s} notebook={d.notebook} again={again} /> : <Step key={s.id} s={s} again={again} />))}</ul>
                </Card>
              )
            })}
          </div>
        ))}
      </div>
    </>
  )
}

function Mark({ state }: { state: AssistantStep['state'] }) {
  const { t } = useI18n()
  if (state === 'done')
    return (
      <span className="grid size-6 shrink-0 place-items-center rounded-full bg-ok-2/20 text-ok">
        <Check size={14} strokeWidth={2.4} aria-label={t('newpc.stateDone')} />
      </span>
    )
  if (state === 'unknown') return <CircleHelp size={24} strokeWidth={1.4} className="shrink-0 text-mute" aria-label={t('newpc.stateUnknown')} />
  return <span role="img" aria-label={t('newpc.statePending')} className="size-6 shrink-0 rounded-full border-[1.5px] border-dashed border-fill" />
}

function Step({ s, again }: { s: AssistantStep; again: () => Promise<void> }) {
  const { t } = useI18n()
  const elevated = useApp()?.elevated ?? false
  const [busy, setBusy] = useState(false)
  const run = async (f: () => Promise<unknown>) => {
    setBusy(true)
    await f().catch(fail)
    setBusy(false)
  }
  const act = async () => {
    await applyWithGuard(s, elevated)
    if (s.action?.kind === 'fix') await again()
  }
  return (
    <li className="flex items-start gap-3.5 border-b border-line-soft py-3.5 first:pt-0 last:border-0 last:pb-0">
      <Mark state={s.state} />
      <div className="min-w-0 flex-1">
        <div className="font-medium">{s.title}</div>
        <div className="num text-[13px] text-mute">{s.manual && s.ts ? t('newpc.checkedOn', { when: dateTime(s.ts) }) : s.found}</div>
        {s.state !== 'done' && <p className="mt-1 text-[13px] text-mute">{s.why}</p>}
        {s.manual && (
          <label className="mt-2 inline-flex items-center gap-2 text-[13px]">
            <Checkbox label={t('newpc.markLabel', { title: s.title })} checked={s.state === 'done'} disabled={busy} onChange={(done) => void run(() => api('assistant.mark', { id: s.id, done }).then(again))} />
            {t('newpc.markOk')}
          </label>
        )}
      </div>
      {s.action && (s.manual || s.state !== 'done') && (
        <Button size="sm" busy={busy && !s.manual} onClick={() => void run(act)}>
          {s.action.label}
        </Button>
      )}
    </li>
  )
}

function Thermal({ s, notebook, again }: { s: AssistantStep; notebook: boolean; again: () => Promise<void> }) {
  const { t } = useI18n()
  const job = useJob('stress.status', 'assistant.validate', 'stress.stop', 500)
  const st = job.data
  // When it ends, the item is read again to show the result.
  const was = useRef(false)
  useEffect(() => {
    if (was.current && !job.running) void again()
    was.current = job.running
  }, [job.running, again])
  return (
    <li className="flex flex-col gap-5">
      <div className="flex items-start gap-3.5">
        <Mark state={s.state} />
        <div className="min-w-0 flex-1">
          <div className="font-medium">{s.title}</div>
          <div className="num text-[13px] text-mute">{s.ts ? `${s.found} · ${dateTime(s.ts)}` : s.found}</div>
          {s.state !== 'done' && (
            <p className="mt-1 text-[13px] text-mute">
              {t('newpc.thermalWhy', { why: s.why, notebook: notebook ? t('newpc.notebookHint') : '' })}
            </p>
          )}
        </div>
        {job.running ? (
          <Button size="sm" variant="danger" icon={Square} onClick={() => void job.stop()}>
            {t('common.stop')}
          </Button>
        ) : (
          <Button size="sm" icon={Flame} busy={job.busy} onClick={() => void job.start()}>
            {s.ts ? t('common.repeat') : t('common.start')}
          </Button>
        )}
      </div>
      {job.running && st && (
        <>
          <div className="flex items-center gap-4">
            <Meter label={t('common.progress')} value={st.elapsed} max={st.seconds || 1} />
            <span className="num shrink-0 text-[13px] text-mute">{st.starting ? t('common.preparing') : t('common.timeLeft', { t: timer(st.seconds - st.elapsed) })}</span>
          </div>
          <LiveTemps />
        </>
      )}
    </li>
  )
}

/** Readings during the validation. */
function LiveTemps() {
  const snap = useSnapshot()
  const gpu = primaryGpu(snap)
  return (
    <dl className="grid gap-4 sm:grid-cols-2">
      <Part name="CPU" heat={snap?.cpu.temp} mhz={snap?.cpu.clockAvgMhz} w={snap?.cpu.powerW} />
      {gpu && <Part name="GPU" heat={gpu.temp} mhz={gpu.coreMhz} w={gpu.powerW} />}
    </dl>
  )
}

function Part({ name, heat, mhz, w }: { name: string; heat: SensorValue | undefined; mhz: SensorValue | undefined; w: SensorValue | undefined }) {
  const { t } = useI18n()
  const v = val(heat)
  return (
    <div>
      <dt className="text-[13px] text-mute">{name}</dt>
      <dd className="num">
        <span className="text-[22px] leading-8 font-semibold">
          <SensorText value={heat} format={temp} />
        </span>
        <Meter className="my-1.5" value={v === null ? null : Math.max(0, v - 30)} max={65} tone={toneFor(v, 85, 93)} label={t('newpc.tempOf', { name })} />
        <span className="flex gap-4 text-[13px] text-mute">
          <SensorText value={mhz} format={clock} />
          <SensorText value={w} format={watts} />
        </span>
      </dd>
    </div>
  )
}
