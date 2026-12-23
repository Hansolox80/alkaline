import { Globe, Play, Router, Server, Square, type LucideIcon } from 'lucide-react'
import { useMemo } from 'react'
import { Badge, Button, Card, Empty, Legend, LineChart, Meter, Page, Resolve, SeverityIcon, type ChartSeries } from '@/components/ui'
import { useJob } from '@/lib/job'
import type { LagStatus, Severity } from '@/types/ipc'
import { jitterTone, loss, lossTone, ms, pingTone, toneText } from './shared'

type Part = LagStatus['legs'][number]['part']

const PARTS: Record<Part, { title: string; what: string; missing: string; icon: LucideIcon }> = {
  router: { title: 'Seu roteador', what: 'Cabo ou Wi-Fi da sua casa', missing: 'O roteador não respondeu.', icon: Router },
  provider: { title: 'Provedor', what: 'Primeiro equipamento fora de casa', missing: 'O provedor não responde a este tipo de teste.', icon: Server },
  internet: { title: 'Internet', what: 'Servidor externo (1.1.1.1)', missing: 'Sem resposta da internet.', icon: Globe },
}

const SEVERITY: Record<NonNullable<LagStatus['verdict']>['origin'], Severity> = {
  none: 'ok',
  local: 'warn',
  provider: 'warn',
  internet: 'info',
  offline: 'critical',
}

export default function Lag() {
  const job = useJob('network.lagStatus', 'network.lagStart', 'network.lagStop', 300)
  return (
    <Page
      title="Origem do lag"
      subtitle="Em 15 segundos, descobre se o problema está na sua casa, no provedor ou na internet"
      action={
        job.running ? (
          <Button icon={Square} onClick={() => void job.stop()}>
            Parar
          </Button>
        ) : (
          <Button variant="primary" icon={Play} busy={job.busy} onClick={() => void job.start()}>
            {job.data?.verdict ? 'Testar de novo' : 'Iniciar teste'}
          </Button>
        )
      }
    >
      <Resolve q={job}>{(d) => <View d={d} />}</Resolve>
    </Page>
  )
}

function View({ d }: { d: LagStatus }) {
  const series = useMemo<ChartSeries[]>(
    () => d.legs.filter((l) => l.samples.some((x) => x !== null)).map((l) => ({ id: l.part, label: PARTS[l.part].title, values: l.samples })),
    [d.legs],
  )
  const n = Math.max(0, ...d.legs.map((l) => l.samples.length))
  const times = useMemo(() => Array.from({ length: n }, (_, i) => i * 200), [n])

  if (!d.running && !d.legs.length) {
    return (
      <Card>
        <Empty icon={Globe} title={d.error ?? 'Nenhum teste feito ainda'}>
          O teste envia pequenos pacotes ao seu roteador, ao provedor e a um servidor externo. Feche downloads antes de começar.
        </Empty>
      </Card>
    )
  }
  return (
    <>
      {d.verdict && (
        <Card>
          <div className="flex items-start gap-4">
            <span className="mt-1">
              <SeverityIcon severity={SEVERITY[d.verdict.origin]} size={22} />
            </span>
            <div className="min-w-0">
              <h2 className="text-[18px] leading-7 font-semibold">{d.verdict.title}</h2>
              <p className="mt-0.5 max-w-3xl text-mute">{d.verdict.text}</p>
              {d.verdict.tips.length > 0 && (
                <ul className="mt-3 flex list-disc flex-col gap-1 pl-5 marker:text-faint">
                  {d.verdict.tips.map((t) => (
                    <li key={t}>{t}</li>
                  ))}
                </ul>
              )}
            </div>
          </div>
        </Card>
      )}
      {d.running && (
        <Card title={d.legs.length ? 'Medindo os três trechos' : 'Procurando o caminho até a internet'} action={d.wifi && <Badge>Conectado por Wi-Fi</Badge>}>
          <Meter value={d.progress * 100} label="Progresso do teste" />
        </Card>
      )}
      <div className="grid gap-5 lg:grid-cols-3">
        {d.legs.map((l) => {
          const p = PARTS[l.part]
          return (
            <Card key={l.part} eyebrow={p.what} title={p.title} action={<p.icon size={18} strokeWidth={1.6} className="text-mute" aria-hidden />}>
              {l.host === null ? (
                <p className="text-[13px] text-mute">{p.missing}</p>
              ) : (
                <>
                  <div className={`num text-[34px] leading-10 font-semibold tracking-[-0.01em] ${toneText[pingTone(l.stats.avg)] ?? ''}`}>{ms(l.stats.avg)}</div>
                  <dl className="num mt-3 grid grid-cols-[1fr_auto] gap-y-1.5 text-[13px]">
                    <dt className="text-mute">Perda de pacotes</dt>
                    <dd className={toneText[lossTone(l.stats)]}>{loss(l.stats)}</dd>
                    <dt className="text-mute">Oscilação (jitter)</dt>
                    <dd className={toneText[jitterTone(l.stats.jitter)]}>{ms(l.stats.jitter)}</dd>
                    <dt className="text-mute">Pior resposta</dt>
                    <dd>{ms(l.stats.max)}</dd>
                    <dt className="text-mute">Endereço</dt>
                    <dd className="selectable">{l.host}</dd>
                  </dl>
                </>
              )}
            </Card>
          )
        })}
      </div>
      {series.length > 0 && (
        <Card title="Tempo de resposta" subtitle="Falhas na linha são pacotes perdidos" action={<Legend series={series} format={(v) => ms(v)} />}>
          <LineChart times={times} series={series} label="Tempo de resposta de cada trecho" height={230} unit="ms" min={0} xAxis="elapsed" maxGap={300} />
        </Card>
      )}
      {d.error && <p className="text-[13px] text-warn">{d.error}</p>}
    </>
  )
}
