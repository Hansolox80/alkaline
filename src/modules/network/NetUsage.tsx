import { ArrowDown, ArrowUp } from 'lucide-react'
import { useMemo, useRef, useState } from 'react'
import { Card, Legend, LineChart, Page, Resolve, SearchInput, sensorReason, type ChartSeries } from '@/components/ui'
import { bits, num, rate } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import { useSnapshot, val } from '@/lib/telemetry'
import { AdminNote, AppList, NET_DENIED } from '../activity/Usage'

const KEEP = 180

interface History {
  ts: number[]
  down: (number | null)[]
  up: (number | null)[]
}

/** Guarda os últimos minutos enquanto a tela está aberta, a partir da telemetria leve que já existe. */
function useNetHistory(): History {
  const s = useSnapshot()
  const h = useRef<History>({ ts: [], down: [], up: [] })
  return useMemo(() => {
    if (s && s.ts !== h.current.ts.at(-1)) {
      const push = <T,>(a: T[], v: T) => [...a, v].slice(-KEEP)
      const mb = (v: number | null) => (v === null ? null : (v * 8) / 1e6)
      h.current = { ts: push(h.current.ts, s.ts), down: push(h.current.down, mb(val(s.net.down))), up: push(h.current.up, mb(val(s.net.up))) }
    }
    return h.current
  }, [s])
}

export default function NetUsage() {
  const s = useSnapshot()
  const h = useNetHistory()
  const info = useApi('network.info')
  const q = useApi('activity.status', undefined, { every: 1500 })
  const [text, setText] = useState('')
  const series = useMemo<ChartSeries[]>(
    () => [
      { id: 'down', label: 'Recebendo', values: h.down, area: true },
      { id: 'up', label: 'Enviando', values: h.up },
    ],
    [h],
  )
  const a = info.data?.adapter
  return (
    <Page title="Banda por programa" subtitle="Quem está baixando e enviando agora">
      <Card
        title={a ? a.name : 'Tráfego do PC'}
        subtitle={a ? [a.description, a.linkBps > 0 ? `conexão de ${bits(a.linkBps)}` : ''].filter(Boolean).join(' · ') : undefined}
        action={<Legend series={series} />}
      >
        <div className="mb-4 flex gap-10">
          <Speed icon={ArrowDown} label="Recebendo" v={s?.net.down} />
          <Speed icon={ArrowUp} label="Enviando" v={s?.net.up} />
        </div>
        <LineChart times={h.ts} series={series} label="Velocidade da rede em megabits por segundo" height={190} unit="Mb/s" digits={1} min={0} windowMs={KEEP * 1000} />
      </Card>
      <Card title="Programas" action={<SearchInput value={text} onChange={setText} placeholder="Filtrar programa" className="w-56" />}>
        <Resolve q={q} loading="Medindo o uso">
          {(d) => (
            <>
              {d.ready && d.apps.every((x) => x.down === null) && (
                <div className="mb-2">
                  <AdminNote denied={NET_DENIED}>A velocidade por programa exige o modo completo. Abaixo, as conexões abertas por cada um.</AdminNote>
                </div>
              )}
              <AppList d={d} by="net" limit={40} query={text} />
            </>
          )}
        </Resolve>
      </Card>
    </Page>
  )
}

function Speed({ icon: Icon, label, v }: { icon: typeof ArrowDown; label: string; v: Parameters<typeof val>[0] }) {
  const n = val(v)
  return (
    <div className="flex items-center gap-3">
      <Icon size={18} strokeWidth={1.7} className="text-mute" aria-hidden />
      <div>
        <div className="text-[13px] text-mute">{label}</div>
        {n === null ? (
          <div className="text-mute">{v ? sensorReason(v) : 'Aguardando'}</div>
        ) : (
          <div className="num text-[22px] leading-7 font-semibold">
            {num((n * 8) / 1e6, 1)} Mb/s <span className="text-[13px] font-normal text-mute">{rate(n)}</span>
          </div>
        )}
      </div>
    </div>
  )
}
