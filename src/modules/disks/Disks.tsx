import { RefreshCw } from 'lucide-react'
import { useState } from 'react'
import { Badge, Button, Card, Donut, Empty, KV, Meter, Note, Page, Resolve, SensorText, Table, Td, Term, Th, Tr, cn, sensorReason, toneFor, type BadgeTone } from '@/components/ui'
import { diskSize, mem, num, pct } from '@/lib/format'
import { useApi, api } from '@/lib/ipc'
import { busLabel } from '@/modules/system/System'
import type { Disks as DiskData, Health, SensorValue } from '@/types/ipc'

export const HEALTH: Record<Health, { label: string; tone: BadgeTone }> = {
  healthy: { label: 'SAUDÁVEL', tone: 'ok' },
  warning: { label: 'ATENÇÃO', tone: 'warn' },
  critical: { label: 'CRÍTICO', tone: 'crit' },
  unknown: { label: 'SEM DADOS', tone: 'neutral' },
}

export default function Disks() {
  const q = useApi('disks.list', undefined, { every: 30_000 })
  const [busy, setBusy] = useState(false)
  const again = async () => {
    setBusy(true)
    await api('disks.list', { force: true }).catch(() => undefined)
    await q.refresh()
    setBusy(false)
  }
  return (
    <Page
      title="Discos"
      subtitle={
        <>
          Saúde medida pelo próprio disco (<Term k="S.M.A.R.T." />)
        </>
      }
      action={
        <Button icon={RefreshCw} busy={busy} onClick={() => void again()}>
          Ler de novo
        </Button>
      }
    >
      <Resolve q={q} loading="Consultando os discos">
        {(d) =>
          d.disks.length === 0 ? (
            <Empty title="Nenhum disco físico encontrado" />
          ) : (
            <>
              {d.disks.map((x) => (
                <DiskCard key={x.disk.index} d={x} volumes={d.volumes} />
              ))}
            </>
          )
        }
      </Resolve>
    </Page>
  )
}

const tb = (b: number) => (b >= 1e12 ? `${num(b / 1e12, b < 1e13 ? 1 : 0)} TB` : `${num(b / 1e9)} GB`)

function DiskCard({ d, volumes }: { d: DiskData['disks'][number]; volumes: DiskData['volumes'] }) {
  const { disk, smart: s } = d
  const [attrs, setAttrs] = useState(false)
  const h = HEALTH[s.status]
  const life = s.lifePct.state === 'available' ? s.lifePct.value : null
  const mine = volumes.filter((v) => v.disk === disk.index && v.total > 0)
  const row = (label: React.ReactNode, v: SensorValue, f: (n: number) => string): [React.ReactNode, React.ReactNode] => [label, <SensorText key="v" value={v} format={f} />]
  return (
    <Card
      title={disk.model}
      subtitle={`${busLabel(disk)} · ${diskSize(disk.size)}${disk.system ? ' · disco do Windows' : ''}`}
      action={<Badge tone={h.tone}>{h.label}</Badge>}
    >
      <div className="grid gap-x-10 gap-y-5 lg:grid-cols-[auto_1fr_1fr]">
        <Donut
          value={life}
          size={124}
          tone={s.status === 'critical' ? 'crit' : s.status === 'warning' ? 'warn' : life === null ? 'neutral' : 'ok'}
          label={life === null ? 'Vida útil não informada' : `${num(life)}% de vida útil`}
        >
          {life === null ? (
            <span className="px-4 text-[12px] text-mute">Vida útil não informada</span>
          ) : (
            <>
              <span className="num text-[26px] font-semibold">{num(life)}%</span>
              <span className="text-[12px] text-mute">vida útil</span>
            </>
          )}
        </Donut>
        <KV
          rows={[
            row('Temperatura', s.temp, (v) => `${num(v)} °C`),
            row(
              <>
                Total gravado (<Term k="TBW" />)
              </>,
              s.written,
              tb,
            ),
            row('Total lido', s.read, tb),
            row('Horas ligado', s.hours, (v) => `${num(v)} h (${num(v / 24)} dias)`),
          ]}
        />
        <KV
          rows={[
            row('Vezes ligado', s.cycles, (v) => num(v)),
            row('Desligamentos incorretos', s.unsafeShutdowns, (v) => num(v)),
            row(disk.media === 'hdd' ? 'Setores com defeito' : 'Erros de mídia', s.errors, (v) => num(v)),
            row('Blocos reserva', s.sparePct, (v) => pct(v)),
          ]}
        />
      </div>

      {s.reasons.length > 0 && (
        <div className="mt-4 flex flex-col gap-2">
          {s.reasons.map((r) => (
            <Note key={r} tone={s.status === 'critical' ? 'crit' : s.status === 'warning' ? 'warn' : 'neutral'}>
              {r}
            </Note>
          ))}
        </div>
      )}
      {s.status === 'unknown' && s.reasons.length === 0 && (
        <div className="mt-4">
          <Note>{sensorReason(s.lifePct)}</Note>
        </div>
      )}

      {mine.length > 0 && (
        <div className="mt-5 grid gap-4 md:grid-cols-2">
          {mine.map((v) => {
            const used = ((v.total - v.free) / v.total) * 100
            return (
              <div key={v.letter}>
                <div className="num mb-1.5 flex justify-between text-[13px]">
                  <span>
                    {v.letter} {v.label && <span className="text-mute">{v.label}</span>}
                  </span>
                  <span className="text-mute">
                    {mem(v.free, 0)} livres de {mem(v.total, 0)}
                  </span>
                </div>
                <Meter value={used} tone={toneFor(used, 90, 97)} label={`${v.letter} ocupado`} />
              </div>
            )
          })}
        </div>
      )}

      <div className="num mt-4 flex flex-wrap items-center gap-x-5 gap-y-1 text-[12.5px] text-mute">
        {disk.firmware && <span className="selectable">Firmware {disk.firmware}</span>}
        {disk.serial && <span className="selectable">Série {disk.serial}</span>}
        {s.source && <span>Fonte: {s.source}</span>}
        {s.attrs.length > 0 && (
          <Button variant="ghost" size="sm" className="-my-1 ml-auto" aria-expanded={attrs} onClick={() => setAttrs((v) => !v)}>
            {attrs ? 'Ocultar atributos' : `Ver ${s.attrs.length} atributos S.M.A.R.T.`}
          </Button>
        )}
      </div>
      {attrs && (
        <Table className="mt-3">
          <thead>
            <tr>
              <Th>ID</Th>
              <Th>Atributo</Th>
              <Th right>Atual</Th>
              <Th right>Pior</Th>
              <Th right>Limite</Th>
              <Th right>Valor bruto</Th>
            </tr>
          </thead>
          <tbody>
            {s.attrs.map((a) => {
              const bad = a.threshold > 0 && a.current <= a.threshold
              return (
                <Tr key={a.id}>
                  <Td className="num text-mute">{a.id.toString(16).padStart(2, '0').toUpperCase()}</Td>
                  <Td className={cn(bad && 'text-crit')}>{a.name}</Td>
                  <Td right>{a.current}</Td>
                  <Td right>{a.worst}</Td>
                  <Td right className="text-mute">
                    {a.threshold}
                  </Td>
                  <Td right>{num(a.raw)}</Td>
                </Tr>
              )
            })}
          </tbody>
        </Table>
      )}
    </Card>
  )
}
