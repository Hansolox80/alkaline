import { Gauge, Play, Square } from 'lucide-react'
import { useMemo } from 'react'
import { Button, Card, Empty, Legend, LineChart, Meter, Note, Page, Resolve, Stat, Term, ask, type ChartSeries, type Tone } from '@/components/ui'
import { bits, diskSize } from '@/lib/format'
import { useJob } from '@/lib/job'
import { go } from '@/lib/nav'
import type { BloatStatus, PingStats } from '@/types/ipc'
import { loss, lossTone, ms } from './shared'

type Letter = NonNullable<BloatStatus['grade']>['grade']

const GRADE: Record<Letter, { tone: Tone; text: string }> = {
  'A+': { tone: 'ok', text: 'A latência praticamente não muda com a conexão em uso. Ideal para jogos e chamadas.' },
  A: { tone: 'ok', text: 'A latência sobe muito pouco com a conexão em uso.' },
  B: { tone: 'ok', text: 'Há um aumento pequeno. Só jogos competitivos podem sentir.' },
  C: { tone: 'warn', text: 'Downloads de outra pessoa na casa já atrapalham jogos e chamadas.' },
  D: { tone: 'warn', text: 'A conexão fica lenta para responder sempre que está em uso.' },
  F: { tone: 'crit', text: 'Qualquer download ou envio trava jogos e chamadas.' },
}

const PHASE: Record<BloatStatus['phase'], string> = {
  idle: 'Medindo a conexão em repouso',
  download: 'Baixando para encher a conexão',
  upload: 'Enviando para encher a conexão',
  done: 'Concluído',
}

/** Quanto a resposta piorou na fase e quantos pacotes sumiram. */
const change = (up: number | null | undefined, s: PingStats) =>
  [up == null ? null : `+${ms(up)}`, s.lost > 0 ? `${loss(s)} sem resposta` : null].filter(Boolean).join(', ') || 'resposta típica'

const tones: Record<Tone, string> = { neutral: '', ok: 'text-ok', warn: 'text-warn', crit: 'text-crit' }

export default function Bloat() {
  const job = useJob('network.bloatStatus', 'network.bloatStart', 'network.bloatStop', 300)
  const start = async () => {
    const ok = await ask({
      title: 'Iniciar teste de Bufferbloat?',
      body: 'O teste usa a internet: baixa e envia dados aleatórios no servidor público da Cloudflare por cerca de 25 segundos. Em conexões rápidas, pode gastar mais de 1 GB. Evite em planos com limite de dados.',
      confirm: 'Iniciar',
    })
    if (ok) await job.start()
  }
  return (
    <Page
      title="Bufferbloat"
      subtitle={
        <>
          Mostra quanto a resposta piora quando alguém usa a internet da casa (<Term k="Bufferbloat" />)
        </>
      }
      action={
        job.running ? (
          <Button icon={Square} onClick={() => void job.stop()}>
            Parar
          </Button>
        ) : (
          <Button variant="primary" icon={Play} busy={job.busy} onClick={() => void start()}>
            {job.data?.grade ? 'Testar de novo' : 'Iniciar teste'}
          </Button>
        )
      }
    >
      <Resolve q={job}>{(d) => <View d={d} />}</Resolve>
    </Page>
  )
}

function View({ d }: { d: BloatStatus }) {
  const times = useMemo(() => d.samples.map((s) => s.t), [d.samples])
  const series = useMemo<ChartSeries[]>(() => {
    const of = (p: BloatStatus['phase'][]) => d.samples.map((s) => (p.includes(s.phase) ? s.ms : null))
    return [
      { id: 'idle', label: 'Em repouso', values: of(['idle']), color: 'series-2' },
      { id: 'load', label: 'Em uso', values: of(['download', 'upload']), color: 'series-1', area: true },
    ]
  }, [d.samples])
  const marks = useMemo(() => {
    const first = (p: BloatStatus['phase']) => d.samples.find((s) => s.phase === p)?.t
    return ([['download', 'Baixando'], ['upload', 'Enviando']] as const).flatMap(([p, label]) => {
      const t = first(p)
      return t === undefined ? [] : [{ t, label }]
    })
  }, [d.samples])

  if (!d.running && !d.samples.length) {
    return (
      <Card>
        <Empty icon={Gauge} title={d.error ?? 'Nenhum teste feito ainda'}>
          Pause downloads e vídeos em outros aparelhos antes de começar. O teste usa a internet e consome dados do seu plano.
        </Empty>
      </Card>
    )
  }
  const g = d.grade && GRADE[d.grade.grade]
  return (
    <>
      {d.running && (
        <Card title={PHASE[d.phase]}>
          <Meter value={d.progress * 100} label="Progresso do teste" />
        </Card>
      )}
      {d.error && <Note tone="warn">{d.error}</Note>}
      {d.grade && lossTone(d.idle) === 'crit' && (
        <Note tone="warn" action={<Button size="sm" onClick={() => go('net.lag')}>Abrir Origem do lag</Button>}>
          A conexão já perdia pacotes em repouso, então a nota não depende só do uso pesado. Ache primeiro o trecho com falha.
        </Note>
      )}
      {d.grade && g && (
        <Card>
          <div className="flex items-center gap-8">
            <div className={`num w-28 shrink-0 text-center text-[64px] leading-none font-semibold tracking-[-0.03em] ${tones[g.tone]}`}>{d.grade.grade}</div>
            <div className="min-w-0">
              <h2 className="text-[18px] leading-7 font-semibold">Nota da sua conexão em uso</h2>
              <p className="mt-0.5 max-w-3xl text-mute">{g.text}</p>
              {g.tone !== 'ok' && (
                <p className="mt-2 max-w-3xl text-[13px] text-mute">
                  Para melhorar, ative no roteador o SQM (fq_codel ou CAKE) ou o QoS, com o limite em cerca de 90% da velocidade contratada
                  {d.wifi ? '. Repita o teste com cabo: o Wi-Fi também pode causar esse efeito.' : '.'}
                </p>
              )}
            </div>
          </div>
        </Card>
      )}
      <Card title="Resultado por fase">
        <div className="grid grid-cols-2 gap-6 lg:grid-cols-5">
          <Stat label="Em repouso" value={ms(d.idle.median)} hint={change(null, d.idle)} />
          <Stat label="Baixando" value={ms(d.down.median)} hint={change(d.grade?.down, d.down)} />
          <Stat label="Enviando" value={ms(d.up.median)} hint={change(d.grade?.up, d.up)} />
          <Stat label="Download" value={d.downBps === null ? '—' : bits(d.downBps)} hint="velocidade medida" />
          <Stat label="Upload" value={d.upBps === null ? '—' : bits(d.upBps)} hint={d.dataUsed > 0 ? `${diskSize(d.dataUsed)} usados no teste` : 'velocidade medida'} />
        </div>
      </Card>
      <Card title="Tempo de resposta durante o teste" subtitle="Falhas na linha são pacotes perdidos" action={<Legend series={series} />}>
        <LineChart times={times} series={series} marks={marks} label="Ping durante o teste" height={240} unit="ms" min={0} xAxis="elapsed" maxGap={700} />
      </Card>
    </>
  )
}
