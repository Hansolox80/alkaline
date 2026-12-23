import { PlugZap } from 'lucide-react'
import { useMemo } from 'react'
import { Badge, BigSensor, Button, Card, Donut, KV, LineChart, Meter, Note, NumberInput, Page, Resolve, SensorText, SettingRow, Term } from '@/components/ui'
import { setConfig, useConfig } from '@/lib/app'
import { money, num, pct, watts } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import { useLive, val } from '@/lib/telemetry'
import type { Battery, Energy as EnergyData } from '@/types/ipc'

export default function Energy() {
  const cfg = useConfig()
  const q = useApi('energy.status', undefined, { every: cfg?.intervalMs ?? 1000 })
  return (
    <Page title="Energia e custo" subtitle="Consumo do PC agora e quanto ele pesa na conta de luz">
      <Resolve q={q}>
        {(e) => (
          <>
            <div className="grid gap-5 lg:grid-cols-[3fr_2fr]">
              <NowCard e={e} />
              <CostCard e={e} />
            </div>
            {e.batteries.map((b) => (
              <BatteryCard key={b.name} b={b} />
            ))}
            {e.rails.length > 0 && (
              <Card title="Tensões da fonte" subtitle="Tolerância normal: 5% para mais ou para menos">
                <KV cols={3} rows={e.rails.map((r) => [r.name, <SensorText key="v" value={r.volts} format={(v) => `${num(v, 2)} V`} />])} />
              </Card>
            )}
            <SettingsCard battery={e.hasBattery} base={e.baseWatts} auto={e.baseAuto} />
          </>
        )}
      </Resolve>
    </Page>
  )
}

function NowCard({ e }: { e: EnergyData }) {
  const { points } = useLive()
  const chart = useMemo(() => ({ t: points.map((p) => p.ts), v: points.map((p) => p.wallW) }), [points])
  const p = e.power
  return (
    <Card
      title="Consumo atual"
      action={p.source === 'battery' ? <Badge tone="ok">Medido pela bateria</Badge> : <Badge tip="Soma do que CPU e GPU informam, mais o consumo base das outras peças, dividido pela eficiência da fonte.">Estimativa na tomada</Badge>}
    >
      <div className="flex items-baseline gap-3">
        <span className="text-[34px] leading-10 font-semibold tracking-[-0.02em]">
          <BigSensor value={p.wallW} format={watts} />
        </span>
        {p.source === 'components' && val(p.wallW) !== null && (
          <span className="num text-mute">
            <SensorText value={p.measuredW} format={(v) => `${watts(v)} medidos nas peças`} />
          </span>
        )}
      </div>
      {val(p.wallW) !== null && p.missing.length > 0 && (
        <p className="mt-1 text-[13px] text-mute">Sem leitura de {p.missing.join(' e ')}: o consumo real é maior que o mostrado.</p>
      )}
      <LineChart className="mt-4" times={chart.t} series={[{ id: 'w', label: 'Consumo', values: chart.v, area: true }]} label="Consumo ao longo do tempo" height={150} unit="W" min={0} windowMs={5 * 60_000} />
      <ul className="mt-4">
        {e.components.map((c, i) => (
          <li key={c.name + i} className="flex items-center justify-between gap-6 border-b border-line-soft py-2 last:border-0">
            <span className="min-w-0 truncate text-mute">{c.name}</span>
            <SensorText value={c.watts} format={watts} />
          </li>
        ))}
      </ul>
    </Card>
  )
}

function CostCard({ e }: { e: EnergyData }) {
  const cfg = useConfig()
  const p = e.power
  const w = val(p.wallW)
  const day = w !== null && cfg ? (w / 1000) * cfg.kwhPrice * cfg.hoursPerDay : null
  return (
    <Card title="Custo estimado" subtitle={cfg ? `${money(cfg.kwhPrice)} por kWh · ${num(cfg.hoursPerDay, 1, 0)} h por dia` : undefined}>
      <div className="text-[34px] leading-10 font-semibold tracking-[-0.02em]">
        <BigSensor value={p.costMonth} format={(v) => money(v)} />
      </div>
      {val(p.costMonth) !== null && <div className="text-mute">por mês, se o consumo se mantiver</div>}
      <KV
        className="mt-auto pt-6"
        rows={[
          ['Por hora', <SensorText key="h" value={p.costHour} format={(v) => money(v)} />],
          ['Por dia', day === null ? '—' : money(day)],
          ['Por ano', <SensorText key="a" value={p.costMonth} format={(v) => money((v * 365) / 30)} />],
          ['Energia por mês', w !== null && cfg ? `${num((w / 1000) * cfg.hoursPerDay * 30, 1)} kWh` : '—'],
        ]}
      />
    </Card>
  )
}

const wh = (mwh: number) => `${num(mwh / 1000, 1)} Wh`

function BatteryCard({ b }: { b: Battery }) {
  const wear = val(b.wearPct)
  const keep = wear === null ? null : 100 - wear
  const full = val(b.fullMwh)
  const now = val(b.currentMwh)
  const rate = val(b.rateW)
  const charge = full && now !== null ? (now / full) * 100 : null
  // Tempo só faz sentido com a taxa estável e diferente de zero.
  const eta =
    rate !== null && Math.abs(rate) > 0.5 && full && now !== null ? (rate > 0 ? (full - now) / 1000 / rate : now / 1000 / -rate) : null
  const hm = (h: number) => (h >= 1 ? `${Math.floor(h)} h ${Math.round((h % 1) * 60)} min` : `${Math.round(h * 60)} min`)
  return (
    <Card
      title="Bateria"
      subtitle={[b.manufacturer, b.name, b.chemistry].filter(Boolean).join(' · ')}
      action={
        <Badge tone={keep === null ? 'neutral' : keep >= 80 ? 'ok' : keep >= 60 ? 'warn' : 'crit'}>
          {keep === null ? 'Saúde não informada' : keep >= 80 ? 'Saudável' : keep >= 60 ? 'Desgastada' : 'Trocar em breve'}
        </Badge>
      }
    >
      <div className="grid gap-x-10 gap-y-5 lg:grid-cols-[auto_1fr_1fr]">
        <Donut value={keep} size={124} tone={keep === null ? 'neutral' : keep >= 80 ? 'ok' : keep >= 60 ? 'warn' : 'crit'} label="Capacidade restante da bateria">
          {keep === null ? (
            <span className="px-4 text-[12px] text-mute">Sem leitura</span>
          ) : (
            <>
              <span className="num text-[26px] font-semibold">{num(keep)}%</span>
              <span className="text-[12px] text-mute">da original</span>
            </>
          )}
        </Donut>
        <KV
          rows={[
            ['Capacidade de fábrica', <SensorText key="d" value={b.designMwh} format={wh} />],
            ['Capacidade atual', <SensorText key="f" value={b.fullMwh} format={wh} />],
            ['Desgaste', <SensorText key="w" value={b.wearPct} format={(v) => pct(v, 1)} />],
            ['Ciclos de carga', <SensorText key="c" value={b.cycles} format={(v) => num(v)} />],
          ]}
        />
        <KV
          rows={[
            ['Carga agora', charge === null ? '—' : `${pct(charge)} (${wh(now ?? 0)})`],
            ['Tensão', <SensorText key="t" value={b.voltageV} format={(v) => `${num(v, 2)} V`} />],
            [
              rate !== null && rate < 0 ? 'Descarregando a' : 'Carregando a',
              <SensorText key="r" value={b.rateW} format={(v) => (Math.abs(v) < 0.05 ? 'Parada' : watts(Math.abs(v)))} />,
            ],
            [rate !== null && rate > 0 ? 'Carga completa em' : 'Autonomia restante', eta === null ? (b.onAc ? 'Na tomada' : '—') : hm(eta)],
          ]}
        />
      </div>
      {charge !== null && <Meter className="mt-5" value={charge} label="Carga da bateria" />}
    </Card>
  )
}

function SettingsCard({ battery, base, auto }: { battery: boolean; base: number; auto: boolean }) {
  const c = useConfig()
  if (!c) return null
  return (
    <Card title="Ajustes do cálculo">
      <SettingRow title="Tarifa de energia" hint="Veja o valor com impostos na sua conta de luz.">
        <NumberInput label="Tarifa por kWh" value={c.kwhPrice} min={0.01} max={10} digits={2} unit="R$/kWh" width="w-36" onCommit={(v) => void setConfig({ kwhPrice: v })} />
      </SettingRow>
      <SettingRow title="Horas de uso por dia" hint="Usadas para estimar o mês.">
        <NumberInput label="Horas por dia" value={c.hoursPerDay} min={0.5} max={24} digits={1} unit="h" onCommit={(v) => void setConfig({ hoursPerDay: v })} />
      </SettingRow>
      <SettingRow
        title={
          <>
            Eficiência da <Term k="PSU">fonte</Term>
          </>
        }
        hint="80 Plus Bronze: cerca de 85%. Gold: 90%. Platinum: 92%."
      >
        <NumberInput label="Eficiência da fonte" value={c.psuEfficiency} min={50} max={100} unit="%" onCommit={(v) => void setConfig({ psuEfficiency: v })} />
      </SettingRow>
      <SettingRow title="Consumo base" hint={`Placa-mãe, RAM, SSDs${battery ? ' e tela' : ' e ventoinhas'} não têm medidor. ${auto ? 'O valor atual é o típico para este tipo de PC.' : 'Este valor entra na soma.'}`}>
        {!auto && (
          <Button size="sm" variant="ghost" onClick={() => void setConfig({ otherWatts: null })}>
            Usar o típico
          </Button>
        )}
        <NumberInput label="Consumo base" value={base} min={0} max={200} unit="W" onCommit={(v) => void setConfig({ otherWatts: v })} />
      </SettingRow>
      {battery && <Note icon={PlugZap}>Fora da tomada, o consumo vem do medidor da própria bateria e inclui todas as peças.</Note>}
    </Card>
  )
}
