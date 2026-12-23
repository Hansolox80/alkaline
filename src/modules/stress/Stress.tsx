import { Flame, Play, Square } from 'lucide-react'
import { Button, Card, Meter, Note, Page, Segmented, Select, SettingRow, Stat, Toggle } from '@/components/ui'
import { num, timer } from '@/lib/format'
import { useStore } from '@/lib/store'
import { primaryGpu, useSnapshot } from '@/lib/telemetry'
import type { LoadKind } from '@/types/ipc'
import { EndCard, KINDS, LimitFields, LiveParts, prefs, StressCharts, useStress } from './shared'

const DURATIONS = [
  { value: 120, label: '2 min' },
  { value: 300, label: '5 min' },
  { value: 600, label: '10 min' },
  { value: 1800, label: '30 min' },
  { value: 0, label: 'Livre' },
]

export default function StressPage() {
  const { data: s, running, busy, begin, stop } = useStress()
  const p = useStore(prefs)
  const snap = useSnapshot()
  const cores = snap?.cpu.cores.length ?? 0
  const set = (patch: Partial<typeof p>) => prefs.set((v) => ({ ...v, ...patch }))
  const ready = p.cpu || p.gpu
  return (
    <Page
      title="Stress test"
      subtitle="Leva CPU e GPU ao máximo para revelar superaquecimento e instabilidade"
      action={
        running ? (
          <Button variant="danger" icon={Square} onClick={() => void stop()}>
            Parar agora
          </Button>
        ) : (
          <Button variant="primary" icon={Play} busy={busy} disabled={!ready} onClick={() => void begin(p)}>
            Iniciar
          </Button>
        )
      }
    >
      {running && s ? (
        <Card>
          <div className="flex items-center gap-8">
            <Stat size="lg" label={s.starting ? 'Preparando a cena 3D' : 'Tempo de teste'} value={timer(s.elapsed)} />
            <div className="min-w-0 flex-1">
              <Meter label="Progresso" value={s.seconds ? s.elapsed : null} max={s.seconds || 1} />
              <p className="num mt-2 text-[13px] text-mute">
                {s.seconds ? `Faltam ${timer(s.seconds - s.elapsed)}.` : 'Sem tempo definido: roda até você parar.'} O corte térmico está ativo{s.blind && ', mas este PC não informa todas as temperaturas'}.
              </p>
            </div>
          </div>
        </Card>
      ) : (
        <Card title="O que testar">
          <SettingRow title="CPU" hint={snap ? `${snap.cpu.name}, ${num(cores)} threads` : 'Processador'}>
            <Segmented label="Tipo de carga da CPU" value={p.kind} onChange={(kind: LoadKind) => set({ kind })} options={(Object.keys(KINDS) as LoadKind[]).map((k) => ({ value: k, label: KINDS[k].label, tip: KINDS[k].tip, disabled: !p.cpu }))} />
            <Select
              label="Threads usadas"
              disabled={!p.cpu}
              value={p.threads}
              onChange={(threads) => set({ threads })}
              options={[{ value: 0, label: 'Todas as threads' }, ...[1, 2, 4, 6, 8, 12, 16, 24, 32].filter((n) => n < cores).map((n) => ({ value: n, label: `${n} ${n === 1 ? 'thread' : 'threads'}` }))]}
            />
            <Toggle label="Testar a CPU" checked={p.cpu} onChange={(cpu) => set({ cpu })} />
          </SettingRow>
          <SettingRow title="GPU" hint={primaryGpu(snap)?.name ?? 'Placa de vídeo'}>
            <Toggle label="Testar a GPU" checked={p.gpu} onChange={(gpu) => set({ gpu })} />
          </SettingRow>
          <SettingRow title="Duração" hint="Cinco minutos bastam para a temperatura se estabilizar na maioria dos PCs.">
            <Segmented label="Duração" options={DURATIONS} value={p.seconds} onChange={(seconds) => set({ seconds })} />
          </SettingRow>
          <LimitFields disabled={running} />
        </Card>
      )}

      {!running && s?.end && <EndCard end={s.end} s={s} />}
      <LiveParts s={s} running={running} />
      {s && (running || s.end) ? (
        <StressCharts s={s} />
      ) : (
        <Note icon={Flame}>
          Salve seus trabalhos antes de começar. É normal o PC ficar barulhento e lento durante o teste. Em notebooks, deixe na tomada e sobre uma superfície firme.
        </Note>
      )}
    </Page>
  )
}

