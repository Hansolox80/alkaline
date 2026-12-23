import { useState } from 'react'
import { ask, Button, Modal, Segmented, Select, SettingRow, TextInput, Toggle } from '@/components/ui'
import { ago } from '@/lib/format'
import { api, errorCode, errorText, useApi } from '@/lib/ipc'
import { metricText } from '@/lib/measure'
import { persisted, useStore } from '@/lib/store'
import { toast } from '@/lib/toast'
import type { BenchId, SnapArgs } from '@/types/ipc'
import { BENCHES, BENCH_IDS, headline } from '../bench/meta'
import { estimate, jobOf, prefs as benchPrefs, systemDrive } from '../bench/prefs'
import { prefs as stressPrefs } from '../stress/shared'

type Use = 'no' | 'last' | 'now'

const prefs = persisted('snapshots', {
  idle: true,
  idleSeconds: 30,
  load: true,
  target: 'both' as 'cpu' | 'gpu' | 'both',
  loadSeconds: 60,
  bench: { render: 'now', scene: 'now' } as Partial<Record<BenchId, Use>>,
})

const IDEAS = ['Antes da pasta térmica', 'Depois da pasta térmica', 'Antes do driver novo', 'Depois do overclock']
const HOUR = 3_600_000

export function NewSnapshot({ onClose, onStarted }: { onClose: () => void; onStarted: () => void }) {
  const p = useStore(prefs)
  const limits = useStore(stressPrefs)
  const options = useStore(benchPrefs)
  const results = useApi('bench.results')
  const setup = useApi('bench.setup')
  const [name, setName] = useState('')
  const [note, setNote] = useState('')
  const [busy, setBusy] = useState(false)
  const set = (v: Partial<typeof p>) => prefs.set((s) => ({ ...s, ...v }))
  const drive = systemDrive(setup.data, options.drive)

  const rows = BENCH_IDS.map((id) => {
    const last = results.data?.findLast((e) => e.id === id)
    const chosen = p.bench[id] ?? 'no'
    // Sem resultado guardado, "usar o último" não existe.
    const use: Use = chosen === 'last' && !last ? 'no' : chosen
    return { id, last, use, job: jobOf(id, options, drive) }
  })
  const seconds =
    3 + (p.idle ? p.idleSeconds : 0) + (p.load ? p.loadSeconds + 5 : 0) + rows.reduce((s, r) => s + (r.use === 'now' ? estimate(r.job) : 0), 0)

  const start = async (allowBlind = false) => {
    const args: SnapArgs = {
      name,
      note,
      idleSeconds: p.idle ? p.idleSeconds : 0,
      load: p.load ? { cpu: p.target !== 'gpu', gpu: p.target !== 'cpu', seconds: p.loadSeconds } : null,
      cpuLimit: limits.cpuLimit,
      gpuLimit: limits.gpuLimit,
      allowBlind,
      bench: rows.flatMap((r): SnapArgs['bench'] => (r.use === 'now' ? [{ use: 'now', job: r.job }] : r.use === 'last' && r.last ? [{ use: 'last', ts: r.last.ts }] : [])),
    }
    setBusy(true)
    try {
      await api('snapshots.start', args)
      onStarted()
      onClose()
    } catch (e) {
      setBusy(false)
      if (errorCode(e) !== 'no_sensor') {
        toast.error(errorText(e))
        return
      }
      const ok = await ask({
        title: 'Sem leitura de temperatura',
        body: `${errorText(e)} A carga pode rodar por até 2 minutos, e você pode parar se o PC esquentar demais.`,
        confirm: 'Continuar mesmo assim',
      })
      if (ok) await start(true)
    }
  }

  return (
    <Modal
      title="Novo snapshot"
      width={640}
      onClose={onClose}
      footer={
        <>
          <span className="num mr-auto self-center text-[13px] text-mute">Leva cerca de {seconds < 90 ? `${Math.ceil(seconds / 10) * 10} s` : `${Math.round(seconds / 60)} min`}</span>
          <Button onClick={onClose}>Cancelar</Button>
          <Button variant="primary" busy={busy} disabled={!name.trim()} onClick={() => void start()}>
            Criar snapshot
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3 pt-2 text-ink">
        <TextInput className="w-full" aria-label="Nome" placeholder="Nome, por exemplo: Antes da pasta térmica" value={name} maxLength={80} autoFocus onChange={(e) => setName(e.target.value)} />
        <div className="flex flex-wrap gap-2">
          {IDEAS.map((i) => (
            <button key={i} type="button" onClick={() => setName(i)} className="rounded-md border border-line px-2.5 py-1 text-[12.5px] text-mute hover:border-line-strong hover:text-ink">
              {i}
            </button>
          ))}
        </div>
        <TextInput className="w-full" aria-label="Observação" placeholder="Observação (opcional)" value={note} maxLength={400} onChange={(e) => setNote(e.target.value)} />
        <div className="mt-1">
          <SettingRow title="Temperatura em repouso" hint="Feche os programas e não use o PC durante a medição.">
            <Segmented
              label="Duração em repouso"
              value={p.idleSeconds}
              onChange={(idleSeconds) => set({ idleSeconds })}
              options={[30, 60, 180].map((v) => ({ value: v, label: v < 60 ? `${v} s` : `${v / 60} min`, disabled: !p.idle }))}
            />
            <Toggle label="Medir em repouso" checked={p.idle} onChange={(idle) => set({ idle })} />
          </SettingRow>
          <SettingRow title="Temperatura em carga" hint={`Para sozinho em ${limits.cpuLimit} °C na CPU ou ${limits.gpuLimit} °C na GPU.`}>
            <Select
              label="O que levar ao máximo"
              value={p.target}
              disabled={!p.load}
              onChange={(target) => set({ target })}
              options={[
                { value: 'both' as const, label: 'CPU e GPU' },
                { value: 'cpu' as const, label: 'Só CPU' },
                { value: 'gpu' as const, label: 'Só GPU' },
              ]}
            />
            <Segmented
              label="Duração da carga"
              value={p.loadSeconds}
              onChange={(loadSeconds) => set({ loadSeconds })}
              options={[60, 120, 300].map((v) => ({ value: v, label: `${v / 60} min`, disabled: !p.load }))}
            />
            <Toggle label="Medir em carga" checked={p.load} onChange={(load) => set({ load })} />
          </SettingRow>
        </div>
        <div>
          <h3 className="mb-1 font-medium">Benchmarks</h3>
          <p className="mb-2 text-[13px] text-mute">Os testes usam as opções escolhidas na tela de benchmarks.</p>
          <div className="grid gap-x-6 gap-y-2 sm:grid-cols-2">
            {rows.map((r) => {
              const main = r.last && headline(r.last)
              return (
                <div key={r.id} className="flex items-center justify-between gap-3">
                  <span>{BENCHES[r.id].title}</span>
                  <Select
                    className="w-44"
                    label={BENCHES[r.id].title}
                    value={r.use}
                    onChange={(use) => set({ bench: { ...p.bench, [r.id]: use } })}
                    options={[
                      { value: 'no' as const, label: 'Não incluir' },
                      { value: 'now' as const, label: 'Medir agora' },
                      ...(r.last && main ? [{ value: 'last' as const, label: `${metricText(main)}, ${ago(r.last.ts)}${Date.now() - r.last.ts > 24 * HOUR ? ' (antigo)' : ''}` }] : []),
                    ]}
                  />
                </div>
              )
            })}
          </div>
        </div>
      </div>
    </Modal>
  )
}
