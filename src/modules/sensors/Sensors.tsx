import { RotateCcw, Settings2, X } from 'lucide-react'
import { useEffect, useMemo, useState } from 'react'
import {
  Badge,
  Button,
  Card,
  Empty,
  IconButton,
  LineChart,
  Page,
  Resolve,
  SearchInput,
  Segmented,
  SensorText,
  SortTh,
  Table,
  Td,
  Tr,
  cn,
  type BadgeTone,
  type Sort,
} from '@/components/ui'
import { useConfig } from '@/lib/app'
import { fold, num, plural } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { elevate, intentStore } from '@/lib/nav'
import type { ProviderStatus, SensorKind, SensorRow } from '@/types/ipc'

type Filter = 'all' | SensorKind | 'data+'
const FILTERS: { value: Filter; label: string }[] = [
  { value: 'all', label: 'Todos' },
  { value: 'temperature', label: 'Temperatura' },
  { value: 'load', label: 'Carga' },
  { value: 'clock', label: 'Clock' },
  { value: 'power', label: 'Consumo' },
  { value: 'voltage', label: 'Tensão' },
  { value: 'fan', label: 'Ventoinha' },
  { value: 'control', label: 'Controle' },
  { value: 'data+', label: 'Dados' },
]

const KIND: Record<SensorKind, string> = {
  temperature: 'Temperatura',
  load: 'Carga',
  clock: 'Clock',
  power: 'Consumo',
  voltage: 'Tensão',
  current: 'Corrente',
  fan: 'Ventoinha',
  control: 'Controle',
  data: 'Dados',
  throughput: 'Transferência',
}

const matches = (k: SensorKind, f: Filter) =>
  f === 'all' || k === f || (f === 'data+' && (k === 'data' || k === 'throughput')) || (f === 'voltage' && k === 'current')

const digits: Record<SensorKind, number> = {
  temperature: 1,
  load: 1,
  clock: 0,
  power: 1,
  voltage: 3,
  current: 2,
  fan: 0,
  control: 0,
  data: 1,
  throughput: 2,
}
export const sensorNum = (r: { kind: SensorKind; unit: string }, v: number | null) => (v === null ? '—' : `${num(v, digits[r.kind])} ${r.unit}`)

type Key = 'name' | 'kind' | 'value' | 'min' | 'max'

const cur = (r: SensorRow) => (r.value.state === 'available' ? r.value.value : null)

/** Leituras existentes primeiro; sem leitura sempre no fim, em qualquer direção. */
function compare(a: SensorRow, b: SensorRow, s: Sort<Key>): number {
  const d = s.desc ? -1 : 1
  if (s.key === 'name') return d * a.name.localeCompare(b.name, 'pt-BR', { numeric: true })
  if (s.key === 'kind') return d * KIND[a.kind].localeCompare(KIND[b.kind]) || a.name.localeCompare(b.name, 'pt-BR', { numeric: true })
  const [x, y] = s.key === 'value' ? [cur(a), cur(b)] : [a[s.key], b[s.key]]
  if (x === null || y === null) return Number(x === null) - Number(y === null)
  return d * (x - y)
}

export default function Sensors() {
  const every = useConfig()?.intervalMs ?? 1000
  const q = useApi('sensors.list', undefined, { every })
  const [find, setFind] = useState('')
  const [filter, setFilter] = useState<Filter>('all')
  const [sort, setSort] = useState<Sort<Key> | null>(null)
  const [selected, setSelected] = useState<string | null>(() => intentStore.get())
  const [sources, setSources] = useState(false)

  useEffect(() => intentStore.set(null), [])

  const groups = useMemo(() => {
    const f = fold(find)
    const rows = (q.data ?? []).filter((r) => matches(r.kind, filter) && fold(`${r.name} ${r.hw} ${KIND[r.kind]}`).includes(f))
    if (sort) return [{ hw: null, rows: [...rows].sort((a, b) => compare(a, b, sort)) }]
    const by = new Map<string, SensorRow[]>()
    for (const r of rows) {
      const g = by.get(r.hw)
      if (g) g.push(r)
      else by.set(r.hw, [r])
    }
    return [...by].map(([hw, rows]) => ({ hw, rows }))
  }, [q.data, find, filter, sort])

  const picked = q.data?.find((r) => r.id === selected)
  const total = groups.reduce((n, g) => n + g.rows.length, 0)
  const head = { sort: sort ?? { key: 'name' as Key, desc: false }, onSort: setSort }

  return (
    <Page
      title="Sensores"
      subtitle="Todas as leituras do PC. Clique em uma linha para ver o gráfico."
      action={
        <>
          <Button icon={Settings2} onClick={() => setSources((v) => !v)} aria-expanded={sources}>
            Fontes de leitura
          </Button>
          <Button icon={RotateCcw} onClick={() => void api('sensors.reset').then(q.refresh)}>
            Zerar mín. e máx.
          </Button>
        </>
      }
    >
      {sources && <Providers />}
      <div className="flex flex-wrap items-center gap-3">
        <SearchInput value={find} onChange={setFind} placeholder="Buscar sensor" className="w-64" />
        <Segmented label="Tipo de sensor" options={FILTERS} value={filter} onChange={setFilter} />
        <span className="num ml-auto text-[13px] text-mute">{plural(total, 'sensor', 'sensores')}</span>
      </div>

      {picked && <History row={picked} every={every} onClose={() => setSelected(null)} />}

      <Card>
        <Resolve q={q}>
          {() =>
            total === 0 ? (
              <Empty title="Nenhum sensor encontrado">Altere a busca ou o filtro.</Empty>
            ) : (
              <Table>
                <thead>
                  <tr>
                    <SortTh k="name" {...head}>
                      Sensor
                    </SortTh>
                    <SortTh k="kind" {...head}>
                      Tipo
                    </SortTh>
                    <SortTh k="value" right {...head}>
                      Atual
                    </SortTh>
                    <SortTh k="min" right {...head}>
                      Mín.
                    </SortTh>
                    <SortTh k="max" right {...head}>
                      Máx.
                    </SortTh>
                  </tr>
                </thead>
                {groups.map((g) => (
                  <tbody key={g.hw ?? 'todos'}>
                    {g.hw && (
                      <tr>
                        <th colSpan={5} scope="rowgroup" className="border-b border-line-soft pt-4 pb-1.5 pl-1 text-left text-[13px] font-semibold">
                          {g.hw}
                        </th>
                      </tr>
                    )}
                    {g.rows.map((r) => (
                      <Tr key={r.id} selected={r.id === selected} onClick={() => setSelected(r.id === selected ? null : r.id)}>
                        <Td className={cn(g.hw && 'first:pl-4')}>
                          <button type="button" className="text-left" aria-pressed={r.id === selected} data-tip={`Fonte: ${r.source}`}>
                            {r.name}
                          </button>
                          {!g.hw && <span className="ml-2 text-[12px] text-mute">{r.hw}</span>}
                        </Td>
                        <Td className="text-mute">{KIND[r.kind]}</Td>
                        <Td right>
                          <SensorText value={r.value} format={(v) => sensorNum(r, v)} />
                        </Td>
                        <Td right className="text-mute">
                          {sensorNum(r, r.min)}
                        </Td>
                        <Td right className="text-mute">
                          {sensorNum(r, r.max)}
                        </Td>
                      </Tr>
                    ))}
                  </tbody>
                ))}
              </Table>
            )
          }
        </Resolve>
      </Card>
    </Page>
  )
}

function History({ row, every, onClose }: { row: SensorRow; every: number; onClose: () => void }) {
  const q = useApi('sensors.history', { ids: [row.id] }, { every })
  const values = q.data?.[0] ?? []
  // O histórico guarda uma leitura por ciclo; o eixo do tempo vem do intervalo configurado.
  const now = Date.now()
  const times = values.map((_, i) => now - (values.length - 1 - i) * every)
  return (
    <Card
      title={row.name}
      subtitle={`${row.hw} · fonte: ${row.source}`}
      action={
        <>
          <span className="num text-[13px] text-mute">
            mín. <span className="text-ink">{sensorNum(row, row.min)}</span> · máx. <span className="text-ink">{sensorNum(row, row.max)}</span>
          </span>
          <span className="text-[22px] font-semibold">
            <SensorText value={row.value} format={(v) => sensorNum(row, v)} />
          </span>
          <IconButton icon={X} label="Fechar gráfico" onClick={onClose} />
        </>
      }
    >
      <LineChart
        times={times}
        series={[{ id: row.id, label: row.name, values, area: true }]}
        label={`Histórico de ${row.name}`}
        height={180}
        unit={row.unit}
        digits={digits[row.kind]}
        maxGap={every * 4}
      />
    </Card>
  )
}

const STATE: Record<ProviderStatus['state'], { label: string; tone: BadgeTone }> = {
  active: { label: 'Ativo', tone: 'ok' },
  requires_admin: { label: 'Requer Admin', tone: 'neutral' },
  missing_component: { label: 'Falta componente', tone: 'warn' },
  not_present: { label: 'Não se aplica', tone: 'neutral' },
  failed: { label: 'Falhou', tone: 'crit' },
}

function Providers() {
  const q = useApi('sensors.providers', undefined, { every: 5000 })
  return (
    <Card title="Fontes de leitura" subtitle="De onde o alkaline tira cada dado neste PC">
      <Resolve q={q}>
        {(list) => (
          <ul>
            {list.map((p) => (
              <li key={p.id} className="flex items-center gap-4 border-b border-line-soft py-2.5 last:border-0 last:pb-0">
                <div className="min-w-0 flex-1">
                  <div className="font-medium">{p.name}</div>
                  <div className="text-[13px] text-mute">{p.detail}</div>
                </div>
                {p.state === 'requires_admin' && (
                  <Button size="sm" onClick={() => void elevate()}>
                    Reiniciar como Admin
                  </Button>
                )}
                <Badge tone={STATE[p.state].tone}>{STATE[p.state].label}</Badge>
              </li>
            ))}
          </ul>
        )}
      </Resolve>
    </Card>
  )
}
