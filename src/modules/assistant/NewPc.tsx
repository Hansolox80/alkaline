import { Check, CircleHelp, Flame, Sparkles, Square, Undo2 } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { ApplyDialog } from '@/components/ApplyDialog'
import { Button, Card, Checkbox, Meter, Page, Resolve, SensorText, toneFor } from '@/components/ui'
import { useApp } from '@/lib/app'
import { fail } from '@/lib/fail'
import { clock, dateTime, plural, temp, timer, watts } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { useJob } from '@/lib/job'
import { primaryGpu, useSnapshot, val } from '@/lib/telemetry'
import { toast } from '@/lib/toast'
import type { AssistantStatus, AssistantStep, SensorValue } from '@/types/ipc'
import { applyWithGuard } from '../overview/audit'

const TITLES: Record<AssistantStep['group'], string> = {
  screen: 'Tela e mouse',
  performance: 'Desempenho',
  bios: 'BIOS e placa-mãe',
  drivers: 'Drivers',
  devices: 'Periféricos',
  thermal: 'Temperatura',
}
/** O que o alkaline confere sozinho à esquerda; o que depende da pessoa à direita. */
const COLUMNS: AssistantStep['group'][][] = [
  ['screen', 'performance', 'bios', 'drivers'],
  ['devices', 'thermal'],
]

export default function NewPcPage() {
  const [force, setForce] = useState(false)
  const q = useApi('assistant.status', { force })
  const { refresh } = q
  // Depois de qualquer mudança o PC é lido de novo, em vez de usar a última auditoria.
  const again = async () => {
    if (force) await refresh()
    else setForce(true)
  }
  return (
    <Page title="PC novo ou recém-formatado" subtitle="O que conferir e ajustar para o PC render o que deveria" action={q.data && <Actions d={q.data} again={again} />}>
      <Resolve q={q} loading="Conferindo o PC">
        {(d) => <Body d={d} again={again} />}
      </Resolve>
    </Page>
  )
}

const canBatch = (s: AssistantStep) => s.state === 'todo' && s.action?.kind === 'fix' && s.action.target.startsWith('tweak:')

function Actions({ d, again }: { d: AssistantStatus; again: () => Promise<void> }) {
  const elevated = useApp()?.elevated ?? false
  const [open, setOpen] = useState(false)
  const [busy, setBusy] = useState(false)
  const all = d.steps.filter(canBatch)
  const list = all.filter((s) => elevated || !s.action!.needsAdmin)
  const undo = async () => {
    setBusy(true)
    try {
      const n = await api('assistant.undo')
      toast.ok(`${plural(n, 'ajuste desfeito', 'ajustes desfeitos')}.`)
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
    else toast.ok(r.needsReboot ? 'Pronto. Reinicie o Windows para concluir.' : 'Pronto. Dá para desfazer quando quiser.')
  }
  return (
    <>
      {d.changes > 0 && (
        <Button icon={Undo2} busy={busy} onClick={() => void undo()}>
          Desfazer ajustes
        </Button>
      )}
      <Button variant="primary" icon={Sparkles} disabled={!list.length} onClick={() => setOpen(true)}>
        {list.length ? `Ajustar ${plural(list.length, 'item', 'itens')} de uma vez` : 'Nada para ajustar sozinho'}
      </Button>
      {open && (
        <ApplyDialog
          title="Ajustar o Windows"
          confirm="Ajustar"
          items={list.map((s) => ({ title: s.title, hint: s.action!.needsReboot ? `${s.why} Vale depois de reiniciar o Windows.` : s.why }))}
          note={all.length > list.length ? 'Itens que exigem o modo completo ficam de fora.' : undefined}
          onApply={apply}
          onClose={() => setOpen(false)}
        />
      )}
    </>
  )
}

function Body({ d, again }: { d: AssistantStatus; again: () => Promise<void> }) {
  const known = d.steps.filter((s) => s.state !== 'unknown')
  const done = known.filter((s) => s.state === 'done').length
  return (
    <>
      <Card>
        <div className="flex flex-wrap items-center gap-x-8 gap-y-3">
          <div className="num text-[26px] leading-8 font-semibold tracking-[-0.02em]">
            {done} <span className="text-[15px] font-normal tracking-normal text-mute">de {known.length} itens prontos</span>
          </div>
          <div className="min-w-60 flex-1">
            <Meter value={done} max={known.length} tone={done === known.length ? 'ok' : 'neutral'} label="Itens prontos" />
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
                <Card key={g} title={TITLES[g]}>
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
  if (state === 'done')
    return (
      <span className="grid size-6 shrink-0 place-items-center rounded-full bg-ok-2/20 text-ok">
        <Check size={14} strokeWidth={2.4} aria-label="Pronto" />
      </span>
    )
  if (state === 'unknown') return <CircleHelp size={24} strokeWidth={1.4} className="shrink-0 text-mute" aria-label="Não foi possível verificar" />
  return <span role="img" aria-label="Pendente" className="size-6 shrink-0 rounded-full border-[1.5px] border-dashed border-fill" />
}

function Step({ s, again }: { s: AssistantStep; again: () => Promise<void> }) {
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
        <div className="num text-[13px] text-mute">{s.manual && s.ts ? `Conferido em ${dateTime(s.ts)}` : s.found}</div>
        {s.state !== 'done' && <p className="mt-1 text-[13px] text-mute">{s.why}</p>}
        {s.manual && (
          <label className="mt-2 inline-flex items-center gap-2 text-[13px]">
            <Checkbox label={`${s.title}: conferido`} checked={s.state === 'done'} disabled={busy} onChange={(done) => void run(() => api('assistant.mark', { id: s.id, done }).then(again))} />
            Está tudo certo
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
  const job = useJob('stress.status', 'assistant.validate', 'stress.stop', 500)
  const st = job.data
  // Ao terminar, o item é relido para mostrar o resultado.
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
              {s.why} O teste para sozinho se algo esquentar demais.{notebook && ' Deixe o notebook na tomada, sobre uma mesa.'}
            </p>
          )}
        </div>
        {job.running ? (
          <Button size="sm" variant="danger" icon={Square} onClick={() => void job.stop()}>
            Parar
          </Button>
        ) : (
          <Button size="sm" icon={Flame} busy={job.busy} onClick={() => void job.start()}>
            {s.ts ? 'Repetir' : 'Iniciar'}
          </Button>
        )}
      </div>
      {job.running && st && (
        <>
          <div className="flex items-center gap-4">
            <Meter label="Andamento" value={st.elapsed} max={st.seconds || 1} />
            <span className="num shrink-0 text-[13px] text-mute">{st.starting ? 'Preparando' : `Faltam ${timer(st.seconds - st.elapsed)}`}</span>
          </div>
          <LiveTemps />
        </>
      )}
    </li>
  )
}

/** Leituras durante a validação. */
function LiveTemps() {
  const snap = useSnapshot()
  const gpu = primaryGpu(snap)
  return (
    <dl className="grid gap-4 sm:grid-cols-2">
      <Part name="CPU" t={snap?.cpu.temp} mhz={snap?.cpu.clockAvgMhz} w={snap?.cpu.powerW} />
      {gpu && <Part name="GPU" t={gpu.temp} mhz={gpu.coreMhz} w={gpu.powerW} />}
    </dl>
  )
}

function Part({ name, t, mhz, w }: { name: string; t: SensorValue | undefined; mhz: SensorValue | undefined; w: SensorValue | undefined }) {
  const v = val(t)
  return (
    <div>
      <dt className="text-[13px] text-mute">{name}</dt>
      <dd className="num">
        <span className="text-[22px] leading-8 font-semibold">
          <SensorText value={t} format={temp} />
        </span>
        <Meter className="my-1.5" value={v === null ? null : Math.max(0, v - 30)} max={65} tone={toneFor(v, 85, 93)} label={`Temperatura da ${name}`} />
        <span className="flex gap-4 text-[13px] text-mute">
          <SensorText value={mhz} format={clock} />
          <SensorText value={w} format={watts} />
        </span>
      </dd>
    </div>
  )
}
