import { useState, type ReactNode } from 'react'
import { Badge, Button, Card, Empty, KV, Meter, Note, Page, Resolve, Segmented, SensorText, Term, toneFor, type Row } from '@/components/ui'
import { setConfig } from '@/lib/app'
import { driverDate, mem, num, pct, watts } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import { useSnapshot, val } from '@/lib/telemetry'
import type { GpuLive, GpuSheet, Limit, SensorValue } from '@/types/ipc'

const VENDOR = { nvidia: 'NVIDIA', amd: 'AMD', intel: 'Intel', other: 'Outro' }

export const LIMIT_TEXT: Record<Limit, { name: string; about: string }> = {
  thermal: { name: 'Temperatura', about: 'O chip atingiu o limite térmico e baixou o clock para esfriar.' },
  power: { name: 'Limite de energia', about: 'A placa chegou ao consumo máximo permitido. É o comportamento normal sob carga total.' },
  current: { name: 'Corrente', about: 'O limite de corrente elétrica do circuito de alimentação foi atingido.' },
  vrm: { name: 'VRM', about: 'O circuito de alimentação esquentou demais ou recebeu um sinal externo de redução.' },
  reliability: { name: 'Tensão máxima', about: 'O chip chegou à tensão máxima segura para o clock atual.' },
  policy: { name: 'Configuração do sistema', about: 'Um ajuste do driver ou do fabricante fixou o clock.' },
}

function powerLimit(l: NonNullable<GpuSheet['limits']>): string {
  const extra = [l.defaultW !== null && l.defaultW !== l.currentW && `padrão ${num(l.defaultW)} W`, l.rangeW && `ajustável de ${num(l.rangeW[0])} a ${num(l.rangeW[1])} W`].filter(Boolean)
  return `${num(l.currentW)} W${extra.length ? ` (${extra.join(', ')})` : ''}`
}

export default function Gpu() {
  const q = useApi('gpu.list')
  const snap = useSnapshot()
  const [id, setId] = useState<string | null>(null)
  const list = q.data ?? []
  const primary = snap?.gpus[snap.primaryGpu]?.id
  const sheet = list.find((g) => g.id === (id ?? primary)) ?? list[0]
  const live = snap?.gpus.find((g) => g.id === sheet?.id)
  return (
    <Page
      title="Placa de vídeo"
      subtitle="Ficha técnica e leitura ao vivo"
      action={
        list.length > 1 &&
        sheet && (
          <Segmented label="Placa" options={list.map((g) => ({ value: g.id, label: short(g.name) }))} value={sheet.id} onChange={setId} />
        )
      }
    >
      <Resolve q={q} loading="Lendo a placa de vídeo">
        {() => (sheet ? <Content s={sheet} g={live} /> : <Empty title="Nenhuma placa de vídeo encontrada">O Windows não listou adaptadores com driver ativo.</Empty>)}
      </Resolve>
    </Page>
  )
}

const short = (n: string) => n.replace(/NVIDIA |GeForce |AMD |Intel\(R\) |Radeon |\(TM\)|Graphics| Laptop GPU/g, '').trim() || n

function Content({ s, g }: { s: GpuSheet; g: GpuLive | undefined }) {
  const chip: Row[] = [
    ['Arquitetura', s.architecture],
    [s.vendor === 'nvidia' ? 'Núcleos CUDA' : 'Unidades de execução', s.cores && num(s.cores)],
    ['Fabricante da placa', s.boardMaker],
    ['ID do dispositivo', s.deviceId],
    ['Revisão', s.revision],
    ['Versão da VBIOS', s.vbios],
  ]
  const memory: Row[] = [
    ['Capacidade', s.vramBytes ? mem(s.vramBytes) : 'Usa a RAM do sistema'],
    ['Tipo', s.vramType],
    ['Barramento', s.busWidth && `${s.busWidth} bits`],
    ['Largura de banda', s.bandwidthGbs && `${num(s.bandwidthGbs, 1)} GB/s`],
    ['Memória compartilhada', mem(s.sharedBytes)],
  ]
  const c = s.clocks
  const clocks: Row[] = [
    ['Base', c.baseMhz && `${num(c.baseMhz)} MHz`],
    ['Boost de referência', c.boostMhz && `${num(c.boostMhz)} MHz`],
    ['Máximo permitido', c.maxCoreMhz && `${num(c.maxCoreMhz)} MHz`],
    ['Memória', c.memMhz && `${num(c.memMhz)} MHz`],
  ]
  const driver: Row[] = [
    ['Versão', s.driverPublic ?? s.driverVersion],
    ['Versão no Windows', s.driverPublic ? s.driverVersion : undefined],
    ['Data', s.driverDateMs && driverDate(s.driverDateMs)],
    [<Term key="w" k="DWM/WDDM">WDDM</Term>, s.wddm],
    ['DirectX', s.featureLevel],
  ]
  const board: Row[] = [
    [<Term key="p" k="PCIe" />, s.link && `${s.link.gen}.0 x${s.link.width} (máximo ${s.link.maxGen}.0 x${s.link.maxWidth})`],
    [<Term key="r" k="Resizable BAR" />, s.rebar === null ? null : s.rebar ? 'Ativo' : 'Desativado'],
    [<Term key="h" k="HAGS" />, s.hags === null ? null : s.hags ? 'Ativo' : 'Desativado'],
    ['Limite de energia', s.limits && powerLimit(s.limits)],
    ['Temperatura de redução', s.tempSlowdown && `${num(s.tempSlowdown)} °C`],
    ['Temperatura de desligamento', s.tempShutdown && `${num(s.tempShutdown)} °C`],
  ]
  return (
    <div className="grid items-start gap-5 lg:grid-cols-[1fr_340px]">
      <div className="flex min-w-0 flex-col gap-5">
        <section className="card-surface flex items-center gap-4 p-5">
          <div className="min-w-0 flex-1">
            <h2 className="text-[19px] leading-6 font-semibold text-balance">{s.name}</h2>
            <div className="text-mute">{[VENDOR[s.vendor], s.architecture, s.vramBytes > 0 && `${mem(s.vramBytes)} ${s.vramType ?? ''}`].filter(Boolean).join(' · ')}</div>
          </div>
          <Badge>{s.integrated ? 'Integrada' : 'Dedicada'}</Badge>
        </section>
        <div className="grid items-start gap-5 xl:grid-cols-2">
          <Card title="Chip">
            <KV rows={chip} />
          </Card>
          <Card title="Memória">
            <KV rows={memory} />
          </Card>
          <Card title="Clocks de fábrica">
            <KV rows={clocks} />
          </Card>
          <Card title="Driver">
            <KV rows={driver.filter((r) => r[1] !== undefined)} />
          </Card>
        </div>
        <Card title="Barramento e limites">
          <KV rows={board} />
        </Card>
      </div>
      <Live g={g} s={s} />
    </div>
  )
}

function Row2({ name, v, format, meter }: { name: ReactNode; v: SensorValue | undefined; format: (v: number) => string; meter?: ReactNode }) {
  return (
    <div className="border-b border-line-soft py-2.5 last:border-0">
      <div className="flex items-baseline justify-between gap-4">
        <span className="text-mute">{name}</span>
        <SensorText value={v} format={format} className="font-medium" />
      </div>
      {meter && <div className="mt-2">{meter}</div>}
    </div>
  )
}

function Live({ g, s }: { g: GpuLive | undefined; s: GpuSheet }) {
  if (g?.asleep) {
    return (
      <Card title="Ao vivo" className="lg:sticky lg:top-5">
        <Empty title="Em repouso" action={<Button size="sm" onClick={() => void setConfig({ wakeDgpu: true })}>Acordar e ler</Button>}>
          O Windows desligou esta placa para economizar bateria. O alkaline não a acorda sem o seu pedido.
        </Empty>
      </Card>
    )
  }
  const used = val(g?.vramUsed)
  const total = val(g?.vramTotal) ?? s.vramBytes
  const deg = (v: number) => `${num(v)} °C`
  const mhz = (v: number) => `${num(v)} MHz`
  const thin = 'h-1.5'
  return (
    <Card title="Ao vivo" className="lg:sticky lg:top-5">
      <Row2 name="Temperatura" v={g?.temp} format={deg} />
      <Row2 name={<Term k="Hotspot" />} v={g?.hotspot} format={deg} />
      <Row2 name="Memória" v={g?.memTemp} format={deg} />
      <Row2 name="Uso do núcleo" v={g?.load} format={(v) => pct(v)} meter={<Meter className={thin} value={val(g?.load)} label="Uso do núcleo" />} />
      <Row2
        name={<Term k="VRAM">VRAM em uso</Term>}
        v={g?.vramUsed}
        format={(v) => (total ? `${num(v / 1024 ** 3, 1)} / ${num(total / 1024 ** 3, 1)} GB` : mem(v))}
        meter={total > 0 && <Meter className={thin} value={used === null ? null : (used / total) * 100} tone={toneFor(used === null ? null : (used / total) * 100, 95, 99)} label="VRAM em uso" />}
      />
      <Row2 name="Clock do núcleo" v={g?.coreMhz} format={mhz} />
      <Row2 name="Clock da memória" v={g?.memMhz} format={mhz} />
      <Row2
        name="Consumo"
        v={g?.powerW}
        format={(v) => {
          const l = val(g?.powerLimitW)
          return l ? `${watts(v)} de ${num(l)} W` : watts(v)
        }}
      />
      <Row2 name="Tensão" v={g?.voltage} format={(v) => `${num(v, 3)} V`} />
      <Row2 name="Ventoinha" v={g?.fanPct.state === 'available' ? g.fanPct : g?.fanRpm} format={(v) => (g?.fanPct.state === 'available' ? pct(v) : `${num(v)} RPM`)} />
      <Row2 name="Vídeo" v={g?.videoLoad} format={(v) => pct(v)} />
      <div className="pt-3">
        <div className="mb-1.5 text-mute">Motivo de limitação</div>
        {!g?.limitsKnown ? (
          <span className="text-[13px] text-mute">Esta placa não informa o motivo.</span>
        ) : g.limits.length === 0 ? (
          <span>{g.idle ? 'Nenhum: a placa está ociosa' : 'Nenhum'}</span>
        ) : (
          <div className="flex flex-wrap gap-1.5">
            {g.limits.map((l) => (
              <Badge key={l} tone={l === 'thermal' || l === 'vrm' || l === 'current' ? 'warn' : 'neutral'} tip={LIMIT_TEXT[l].about}>
                {LIMIT_TEXT[l].name}
              </Badge>
            ))}
          </div>
        )}
      </div>
      {s.integrated && <Note>GPUs integradas dividem temperatura e consumo com a CPU.</Note>}
    </Card>
  )
}
