import { Pencil, Plus, RotateCcw, Trash2 } from 'lucide-react'
import { useMemo, useState } from 'react'
import { Badge, Button, Card, Empty, IconButton, LineChart, Modal, Page, Resolve, TextInput, type ChartSeries } from '@/components/ui'
import { setConfig, useConfig } from '@/lib/app'
import { useApi } from '@/lib/ipc'
import type { PingLine, PingTarget } from '@/types/ipc'
import { jitterTone, loss, lossTone, ms, pingTone, toneText } from './shared'

const MAX = 6

export default function Ping() {
  const q = useApi('network.ping', undefined, { every: 1000 })
  const [editing, setEditing] = useState(false)
  return (
    <Page
      title="Ping contínuo"
      subtitle="Mede um pacote por segundo para cada servidor enquanto esta tela está aberta"
      action={
        <Button icon={Pencil} onClick={() => setEditing(true)}>
          Editar servidores
        </Button>
      }
    >
      <Resolve q={q} loading="Iniciando">
        {(lines) =>
          lines.length ? (
            <div className="grid gap-5 xl:grid-cols-2">
              {lines.map((l) => (
                <Line key={`${l.name}|${l.host}`} l={l} />
              ))}
            </div>
          ) : (
            <Card>
              <Empty title="Nenhum servidor na lista" action={<Button onClick={() => setEditing(true)}>Adicionar servidor</Button>} />
            </Card>
          )
        }
      </Resolve>
      {editing && <Editor onClose={() => setEditing(false)} />}
    </Page>
  )
}

function Line({ l }: { l: PingLine }) {
  const series = useMemo<ChartSeries[]>(() => [{ id: 'ms', label: 'Ping', values: l.ms, area: true }], [l.ms])
  const s = l.stats
  return (
    <Card
      title={l.name}
      subtitle={<span className="selectable">{l.ip && l.ip !== l.host ? `${l.host} · ${l.ip}` : l.host}</span>}
      action={
        <>
          {l.tcp && <Badge tip="Este servidor ignora ping. O valor é o tempo para abrir uma conexão TCP na porta 443.">via TCP</Badge>}
          <span className={`num text-[26px] leading-8 font-semibold tracking-[-0.01em] ${toneText[pingTone(l.now)] ?? ''}`}>{ms(l.now)}</span>
        </>
      }
    >
      {l.error ? (
        <p className="py-6 text-center text-[13px] text-mute">{l.error}</p>
      ) : (
        <>
          <LineChart times={l.ts} series={series} label={`Ping para ${l.name}`} height={130} unit="ms" min={0} windowMs={300_000} maxGap={1600} />
          <dl className="num mt-4 grid grid-cols-5 gap-3 text-[13px]">
            <Item label="Média" value={ms(s.avg)} />
            <Item label="Mínimo" value={ms(s.min)} />
            <Item label="Máximo" value={ms(s.max)} />
            <Item label="Jitter" value={ms(s.jitter)} cls={s.sent < 10 ? undefined : toneText[jitterTone(s.jitter)]} />
            <Item label="Perda" value={loss(s)} cls={toneText[lossTone(s)]} />
          </dl>
        </>
      )}
    </Card>
  )
}

function Item({ label, value, cls }: { label: string; value: string; cls?: string | undefined }) {
  return (
    <div>
      <dt className="text-mute">{label}</dt>
      <dd className={`font-medium ${cls ?? ''}`}>{value}</dd>
    </div>
  )
}

function Editor({ onClose }: { onClose: () => void }) {
  const cfg = useConfig()
  const [rows, setRows] = useState<PingTarget[]>(cfg?.pingTargets ?? [])
  const patch = (i: number, p: Partial<PingTarget>) => setRows((r) => r.map((x, j) => (j === i ? { ...x, ...p } : x)))
  const clean = rows.map((r) => ({ name: r.name.trim() || r.host.trim(), host: r.host.trim() })).filter((r) => r.host)
  const bad = clean.find((r) => !/^[a-z0-9.-]+$/i.test(r.host))
  /** Uma lista vazia faz o backend voltar aos servidores padrão. */
  const save = async (pingTargets: PingTarget[]) => {
    await setConfig({ pingTargets })
    onClose()
  }
  return (
    <Modal
      title="Servidores do ping"
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" icon={RotateCcw} className="mr-auto" onClick={() => void save([])}>
            Usar os padrões
          </Button>
          <Button onClick={onClose}>Cancelar</Button>
          <Button variant="primary" disabled={Boolean(bad) || clean.length === 0} onClick={() => void save(clean)}>
            Salvar
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-2">
        {rows.map((r, i) => (
          <div key={i} className="grid grid-cols-[1fr_1.6fr_auto] items-center gap-2">
            <TextInput aria-label="Nome" placeholder="Nome" value={r.name} maxLength={40} onChange={(e) => patch(i, { name: e.target.value })} />
            <TextInput aria-label="Endereço" placeholder="Endereço ou IP" value={r.host} maxLength={253} onChange={(e) => patch(i, { host: e.target.value })} />
            <IconButton icon={Trash2} label="Remover" onClick={() => setRows((x) => x.filter((_, j) => j !== i))} />
          </div>
        ))}
      </div>
      {bad && <p className="mt-2 text-[13px] text-warn">“{bad.host}” não é um endereço válido. Use só o nome do servidor, sem http:// nem barras.</p>}
      <Button size="sm" variant="ghost" icon={Plus} className="mt-3" disabled={rows.length >= MAX} onClick={() => setRows((x) => [...x, { name: '', host: '' }])}>
        Adicionar servidor
      </Button>
    </Modal>
  )
}
