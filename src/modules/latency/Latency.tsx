import { Lock, RotateCcw } from 'lucide-react'
import { useMemo } from 'react'
import { Badge, Button, Card, Empty, Legend, LineChart, Note, Page, Resolve, Table, Td, Term, Th, Tr, type BadgeTone, type ChartSeries } from '@/components/ui'
import { duration, num, pct } from '@/lib/format'
import { api, errorText, useApi } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import { toast } from '@/lib/toast'
import type { LatencyStatus } from '@/types/ipc'

const LEVEL: Record<LatencyStatus['level'], { label: string; tone: BadgeTone; audio: string; games: string }> = {
  measuring: { label: 'MEDINDO', tone: 'neutral', audio: 'Aguarde alguns segundos', games: 'Aguarde alguns segundos' },
  great: { label: 'ÓTIMA', tone: 'ok', audio: 'Serve para gravação com buffer pequeno', games: 'Nenhum engasgo por driver' },
  good: { label: 'BOA', tone: 'ok', audio: 'Serve para música e chamadas', games: 'Nenhum engasgo perceptível' },
  warn: { label: 'ATENÇÃO', tone: 'warn', audio: 'Estalos possíveis com buffer pequeno', games: 'Engasgos curtos são possíveis' },
  bad: { label: 'RUIM', tone: 'crit', audio: 'Estalos e falhas prováveis', games: 'Engasgos perceptíveis são prováveis' },
}

/** Microssegundos até 1 ms; depois, milissegundos. */
const us = (v: number) => (v >= 1000 ? `${num(v / 1000, 2)} ms` : `${num(v)} µs`)

export default function Latency() {
  const q = useApi('latency.status', undefined, { every: 1000 })
  const reset = async () => {
    try {
      await api('latency.reset')
      await q.refresh()
    } catch (e) {
      toast.error(errorText(e))
    }
  }
  return (
    <Page
      title="Latência de drivers"
      subtitle={
        <>
          Mede quanto tempo os drivers seguram a CPU (<Term k="DPC" />), causa comum de estalos no som e engasgos
        </>
      }
      action={
        <Button icon={RotateCcw} disabled={!q.data} onClick={() => void reset()}>
          Zerar
        </Button>
      }
    >
      <Resolve q={q} loading="Iniciando a medição">
        {(d) => <View d={d} />}
      </Resolve>
    </Page>
  )
}

function Stat({ label, value, hint }: { label: string; value: string; hint?: string }) {
  return (
    <div className="min-w-0">
      <div className="text-[13px] text-mute">{label}</div>
      <div className="num mt-0.5 text-[24px] leading-8 font-semibold">{value}</div>
      {hint && <div className="text-[12.5px] text-mute">{hint}</div>}
    </div>
  )
}

function View({ d }: { d: LatencyStatus }) {
  const l = LEVEL[d.level]
  const series = useMemo<ChartSeries[]>(
    () =>
      d.detailed
        ? [
            { id: 'dpc', label: 'DPC', values: d.series.dpc, area: true },
            { id: 'isr', label: 'Interrupções', values: d.series.isr },
          ]
        : [{ id: 'wake', label: 'Atraso para acordar', values: d.series.wake, area: true }],
    [d],
  )
  return (
    <>
      <Card
        title="Pior caso desde o início"
        subtitle={`Medindo há ${duration(d.elapsedMs)}. Use o PC normalmente, com som ou jogo aberto.`}
        action={<Badge tone={l.tone}>{l.label}</Badge>}
      >
        <div className="grid grid-cols-2 gap-6 lg:grid-cols-4">
          {d.detailed ? (
            <>
              <Stat label="Maior DPC" value={us(d.maxDpcUs ?? 0)} />
              <Stat label="Maior interrupção" value={us(d.maxIsrUs ?? 0)} />
              <Stat label="Acima de 1 ms" value={num(d.over1ms ?? 0)} hint="rotinas longas demais" />
              <Stat label="Tempo de CPU" value={pct(d.dpcPct + d.isrPct, 1)} hint="gasto em DPC e interrupções" />
            </>
          ) : (
            <>
              <Stat label="Maior atraso" value={us(d.maxWakeUs)} hint="medido por este app" />
              <Stat label="Tempo de CPU" value={pct(d.dpcPct + d.isrPct, 1)} hint="gasto em DPC e interrupções" />
            </>
          )}
        </div>
        <div className="mt-5 grid gap-x-10 gap-y-1 border-t border-line-soft pt-4 text-[13.5px] md:grid-cols-2">
          <div>
            <span className="text-mute">Áudio: </span>
            {l.audio}
          </div>
          <div>
            <span className="text-mute">Jogos: </span>
            {l.games}
          </div>
        </div>
      </Card>

      <Card title="Ao vivo" subtitle="Maior valor a cada meio segundo" action={series.length > 1 && <Legend series={series} format={us} />}>
        <LineChart
          times={d.series.ts}
          series={series}
          label="Latência ao longo do tempo, em microssegundos"
          height={230}
          unit="µs"
          min={0}
          windowMs={120_000}
          {...(d.level === 'warn' || d.level === 'bad' ? { refs: [{ value: d.detailed ? 1000 : 2000, label: 'limite confortável' }] } : {})}
        />
      </Card>

      {d.detailed ? (
        <Card title="Drivers" subtitle="Ordenados pela rotina mais longa">
          {d.drivers.length === 0 ? (
            <Empty title="Aguardando atividade dos drivers" />
          ) : (
            <Table>
              <thead>
                <tr>
                  <Th>Driver</Th>
                  <Th>Descrição</Th>
                  <Th right>Mais longa</Th>
                  <Th right>Média</Th>
                  <Th right>Chamadas</Th>
                  <Th right>Tempo total</Th>
                </tr>
              </thead>
              <tbody>
                {d.drivers.map((x) => (
                  <Tr key={x.name}>
                    <Td className="selectable font-medium">{x.name}</Td>
                    <Td>
                      {[x.description, x.company].filter(Boolean).join(' · ') || <span className="text-mute">Sem descrição</span>}
                      {x.hint && x.maxUs >= 500 && <span className="block text-[12.5px] text-mute">{x.hint}</span>}
                    </Td>
                    <Td right className={x.maxUs >= 2000 ? 'text-crit' : x.maxUs >= 1000 ? 'text-warn' : undefined}>
                      {us(x.maxUs)}
                    </Td>
                    <Td right>{us(x.avgUs)}</Td>
                    <Td right>{num(x.count)}</Td>
                    <Td right>{num(x.totalMs, 1)} ms</Td>
                  </Tr>
                ))}
              </tbody>
            </Table>
          )}
        </Card>
      ) : (
        <Note
          icon={Lock}
          action={
            <Button size="sm" onClick={() => void elevate()}>
              Reiniciar como Admin
            </Button>
          }
        >
          No modo completo, a tabela mostra a duração exata de cada rotina e qual driver é o responsável.
        </Note>
      )}
    </>
  )
}
