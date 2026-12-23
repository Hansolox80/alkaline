import { Check, Info, Play, Square } from 'lucide-react'
import { Button, Card, cn, Meter, Note, Page, Segmented, SettingRow, Slider, Stat, Table, Td, Term, Th, Tr } from '@/components/ui'
import { mem, num, rate, size, time, timer } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import { useJob } from '@/lib/job'
import { persisted, useStore } from '@/lib/store'
import type { RamStatus } from '@/types/ipc'
import { OutcomeIcon } from '../stress/shared'

const prefs = persisted('ramtest', { percent: 80, passes: 2 })
const PASSES = [
  { value: 1, label: '1 passada' },
  { value: 2, label: '2' },
  { value: 4, label: '4' },
  { value: 10, label: '10' },
  { value: 0, label: 'Sem parar' },
]

export default function RamTestPage() {
  const job = useJob('ramtest.status', 'ramtest.start', 'ramtest.stop', 500)
  const s = job.data
  const p = useStore(prefs)
  const room = useApi('ramtest.room', undefined, { every: 3000, enabled: !job.running })
  const bytes = room.data ? Math.min((room.data.free * p.percent) / 100, room.data.usable) : null
  return (
    <Page
      title="Teste de RAM"
      subtitle={
        <>
          Grava e confere padrões de bits na memória livre enquanto vigia os erros <Term k="WHEA" /> do Windows
        </>
      }
      action={
        job.running ? (
          <Button variant="danger" icon={Square} onClick={() => void job.stop()}>
            Parar
          </Button>
        ) : (
          <Button variant="primary" icon={Play} busy={job.busy} onClick={() => void job.start(p)}>
            {bytes === null ? 'Testar' : `Testar ${mem(bytes)}`}
          </Button>
        )
      }
    >
      {job.running && s ? (
        <Live s={s} />
      ) : (
        <Card title="Quanto testar">
          <SettingRow title="Memória usada" hint={room.data ? `${mem(room.data.free)} livres de ${mem(room.data.total)}. Feche programas para testar uma parte maior.` : 'Lendo a memória livre'}>
            <Slider label="Porcentagem da memória livre" min={10} max={95} step={5} value={p.percent} onChange={(percent) => prefs.set((v) => ({ ...v, percent }))} className="w-52" />
            <span className="num min-w-28 text-right whitespace-nowrap">
              {num(p.percent)}% <span className="text-mute">{bytes === null ? '' : `(${mem(bytes)})`}</span>
            </span>
          </SettingRow>
          <SettingRow title="Repetições" hint="Uma passada já acha defeitos claros. Erros raros pedem quatro ou mais.">
            <Segmented label="Repetições" options={PASSES} value={p.passes} onChange={(passes) => prefs.set((v) => ({ ...v, passes }))} />
          </SettingRow>
        </Card>
      )}
      {!job.running && s?.end && <Result s={s} />}
      {s && s.faults.length > 0 && <Faults s={s} />}
      <Note icon={Info}>
        A parte da memória que o Windows e os programas estão usando fica fora do teste. Se um erro continuar aparecendo, confirme com o Diagnóstico de Memória do Windows ou o MemTest86, que rodam antes do sistema iniciar.
      </Note>
    </Page>
  )
}

function Live({ s }: { s: RamStatus }) {
  return (
    <Card>
      <div className="grid grid-cols-2 gap-6 xl:grid-cols-5">
        <Stat size="lg" label={s.starting ? 'Reservando memória' : 'Tempo'} value={timer(s.elapsed)} />
        <Stat label="Em teste" value={s.bytes ? mem(s.bytes) : '—'} hint={s.bytes ? (s.locked ? 'presa na RAM' : 'pode ser paginada pelo Windows') : undefined} />
        <Stat label="Velocidade" value={s.rate ? rate(s.rate) : '—'} hint={s.threads ? `${num(s.threads)} threads` : undefined} />
        <Stat label="Erros de memória" value={num(s.errors)} tone={s.errors ? 'crit' : 'neutral'} hint={`${size(s.processed)} gravados e conferidos`} />
        <Stat label="Erros WHEA" value={num(s.events.length)} tone={s.events.length ? 'crit' : 'neutral'} hint={s.events[0]?.text ?? 'nenhum registrado'} />
      </div>
      <div className="mt-6">
        <div className="num mb-2 flex justify-between text-[13px] text-mute">
          <span>{s.passes ? `Passada ${num(Math.max(1, s.pass))} de ${num(s.passes)}` : `Passada ${num(Math.max(1, s.pass))}`}</span>
          <span>{num(s.progress * 100)}%</span>
        </div>
        <Meter label="Andamento da passada" value={s.progress} max={1} />
      </div>
      <ol className="mt-5 grid grid-cols-2 gap-x-8 gap-y-2 text-[13px] md:grid-cols-3">
        {s.tests.map((t, i) => (
          <li key={t} className={cn('flex items-center gap-2', i === s.test ? 'font-medium' : 'text-mute')}>
            <span className="flex size-4 items-center justify-center">{i < s.test ? <Check size={14} className="text-ok-2" aria-label="Concluído" /> : <span className={cn('size-1.5 rounded-full', i === s.test ? 'bg-ink' : 'bg-line-strong')} />}</span>
            {t}
          </li>
        ))}
      </ol>
    </Card>
  )
}

function Result({ s }: { s: RamStatus }) {
  return (
    <Card>
      <div className="flex items-start gap-3.5" role="status">
        <OutcomeIcon outcome={s.end!.outcome} size={24} />
        <div>
          <div className="text-[16px] font-semibold">{s.end!.title}</div>
          <p className="mt-0.5 text-[13.5px] text-mute">{s.end!.text}</p>
        </div>
      </div>
    </Card>
  )
}

function Faults({ s }: { s: RamStatus }) {
  return (
    <Card title="Erros encontrados" subtitle={s.errors > s.faults.length ? `Mostrando os primeiros ${num(s.faults.length)} de ${num(s.errors)}` : undefined}>
      <Table className="max-h-[360px]">
        <thead>
          <tr>
            <Th>Hora</Th>
            <Th>Padrão</Th>
            <Th right>Posição</Th>
            <Th>Gravado</Th>
            <Th>Lido</Th>
            <Th right>Bits trocados</Th>
          </tr>
        </thead>
        <tbody>
          {s.faults.map((f, i) => (
            <Tr key={i}>
              <Td className="num text-mute">{time(f.ts)}</Td>
              <Td>{f.test}</Td>
              <Td right>{size(f.offset)}</Td>
              <Td className="selectable font-mono text-[12.5px]">{f.expected}</Td>
              <Td className="selectable font-mono text-[12.5px]">{f.found}</Td>
              <Td right>{num(f.bits)}</Td>
            </Tr>
          ))}
        </tbody>
      </Table>
    </Card>
  )
}
