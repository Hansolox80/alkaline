import { RotateCcw } from 'lucide-react'
import { useMemo } from 'react'
import { Badge, Button, Card, LineChart, Meter, Page, Resolve, Stat, Term, cn, type ChartSeries } from '@/components/ui'
import { num, plural } from '@/lib/format'
import { api, errorText, useApi } from '@/lib/ipc'
import { toast } from '@/lib/toast'
import type { MouseStatus } from '@/types/ipc'

const NAMES: Record<MouseStatus['buttons'][number]['id'], string> = {
  left: 'Esquerdo',
  right: 'Direito',
  middle: 'Meio (roda)',
  side1: 'Lateral 1',
  side2: 'Lateral 2',
}

export default function Mouse() {
  const q = useApi('peripherals.mouse', undefined, { every: 150 })
  const reset = async () => {
    try {
      await api('peripherals.mouseReset')
      await q.refresh()
    } catch (e) {
      toast.error(errorText(e))
    }
  }
  return (
    <Page
      title="Mouse"
      subtitle={
        <>
          Mede a <Term k="Polling rate">taxa de leitura</Term> real e encontra cliques duplicados
        </>
      }
      action={
        <Button icon={RotateCcw} onClick={() => void reset()}>
          Zerar
        </Button>
      }
    >
      <Resolve q={q}>{(d) => <View d={d} />}</Resolve>
    </Page>
  )
}

function View({ d }: { d: MouseStatus }) {
  const target = d.nominal ?? 1000
  const { times, series } = useMemo(() => {
    let t = 0
    const times = d.intervals.map((v) => (t += v))
    const series: ChartSeries[] = [{ id: 'ms', label: 'Intervalo', values: d.intervals, area: true }]
    return { times, series }
  }, [d.intervals])
  // Variação relativa ao intervalo ideal: até um quarto é normal no Windows.
  const steady = d.avgMs !== null && d.p95Ms !== null && d.p5Ms !== null ? (d.p95Ms - d.p5Ms) / d.avgMs : null
  return (
    <>
      <Card title="Taxa de leitura" subtitle="Mova o mouse em círculos rápidos, sem parar, por alguns segundos">
        <div className="grid grid-cols-2 items-start gap-6 lg:grid-cols-4">
          <Stat size="lg" label="Agora" value={d.hz === null ? '—' : `${num(d.hz)} Hz`} hint={d.hz === null ? 'mouse parado' : 'leituras por segundo'} />
          <Stat label="Maior taxa sustentada" value={d.peak === null ? '—' : `${num(d.peak)} Hz`} hint={d.nominal === null ? undefined : `compatível com ${num(d.nominal)} Hz`} />
          <Stat label="Intervalo médio" value={d.avgMs === null ? '—' : `${num(d.avgMs, 2)} ms`} hint={d.p95Ms === null ? undefined : `95% abaixo de ${num(d.p95Ms, 2)} ms`} />
          <Stat
            label="Regularidade"
            value={steady === null ? '—' : steady < 0.5 ? 'Boa' : steady < 1.5 ? 'Média' : 'Irregular'}
            tone={steady === null || steady < 1.5 ? 'neutral' : 'warn'}
            hint={steady !== null && steady >= 1.5 ? 'tente outra porta USB ou aproxime o receptor' : undefined}
          />
        </div>
        <div className="mt-5">
          <Meter value={d.hz ?? 0} max={target} label="Taxa atual" />
        </div>
      </Card>
      <Card title="Intervalo entre leituras" subtitle="Quanto mais plana a linha, mais regular é o mouse">
        <LineChart
          times={times}
          series={series}
          label="Intervalo entre leituras do mouse em milissegundos"
          height={190}
          unit="ms"
          digits={2}
          min={0}
          xAxis={false}
          maxGap={1e9}
          empty="Mova o mouse para começar"
          {...(d.nominal ? { refs: [{ value: 1000 / d.nominal, label: `ideal para ${num(d.nominal)} Hz` }] } : {})}
        />
      </Card>
      <Card title="Botões" subtitle="Clique várias vezes em cada botão, devagar. Se um clique contar como dois, o contato está gasto.">
        <div className="grid grid-cols-2 gap-3 md:grid-cols-3 xl:grid-cols-5">
          {d.buttons.map((b) => (
            <div key={b.id} className={cn('rounded-xl border px-4 py-3.5 transition-colors duration-75', b.down ? 'border-line-strong bg-pill' : 'border-line bg-track/50')}>
              <div className="text-[13px] text-mute">{NAMES[b.id]}</div>
              <div className="num mt-0.5 text-[22px] leading-8 font-semibold">{num(b.clicks)}</div>
              <div className="mt-1.5 h-6">
                {b.chatter > 0 ? (
                  <Badge tone="crit">{plural(b.chatter, 'duplicado', 'duplicados')}</Badge>
                ) : (
                  <span className="num text-[12.5px] text-mute">{b.minGap === null ? 'sem cliques' : `menor pausa ${num(b.minGap)} ms`}</span>
                )}
              </div>
            </div>
          ))}
        </div>
      </Card>
    </>
  )
}
