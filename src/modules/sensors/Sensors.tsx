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
  useGrowing,
  type BadgeTone,
  type Sort,
} from '@/components/ui'
import { labeled, t, useI18n, type PlainKey } from '@/i18n'
import { useConfig } from '@/lib/app'
import { byName, fold, num } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { elevate, intentStore } from '@/lib/nav'
import { degrees, tempUnit } from '@/lib/units'
import type { ProviderStatus, SensorKind, SensorRow } from '@/types/ipc'

type Filter = 'all' | SensorKind | 'data+'
const FILTERS: { value: Filter; label: PlainKey }[] = [
  { value: 'all', label: 'common.all' },
  { value: 'temperature', label: 'sensors.temperature' },
  { value: 'load', label: 'sensors.load' },
  { value: 'clock', label: 'sensors.clock' },
  { value: 'power', label: 'sensors.power' },
  { value: 'voltage', label: 'sensors.voltage' },
  { value: 'fan', label: 'sensors.fan' },
  { value: 'control', label: 'sensors.control' },
  { value: 'data+', label: 'sensors.data' },
]

const KIND: Record<SensorKind, PlainKey> = {
  temperature: 'sensors.temperature',
  load: 'sensors.load',
  clock: 'sensors.clock',
  power: 'sensors.power',
  voltage: 'sensors.voltage',
  current: 'sensors.current',
  fan: 'sensors.fan',
  control: 'sensors.control',
  data: 'sensors.data',
  throughput: 'sensors.throughput',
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
export function sensorNum(r: { kind: SensorKind; unit: string }, v: number | null): string {
  if (v === null) return '—'
  if (r.kind === 'temperature') return `${num(degrees(v), digits.temperature)} ${tempUnit()}`
  return `${num(v, digits[r.kind])} ${r.unit}`
}

type Key = 'name' | 'kind' | 'value' | 'min' | 'max'
/** Rows below the name of their hardware, or all together (`null`) when they are sorted. */
interface Group {
  hw: string | null
  rows: SensorRow[]
}

function firsts(groups: Group[], most: number): Group[] {
  let left = most
  return groups.flatMap(({ hw, rows }) => {
    const some = rows.slice(0, left)
    left -= some.length
    return some.length ? [{ hw, rows: some }] : []
  })
}

const cur = (r: SensorRow) => (r.value.state === 'available' ? r.value.value : null)

/** Existing readings first; rows without a reading always at the end, in either direction. */
function compare(a: SensorRow, b: SensorRow, s: Sort<Key>): number {
  const d = s.desc ? -1 : 1
  if (s.key === 'name') return d * byName(a.name, b.name)
  if (s.key === 'kind') return d * byName(t(KIND[a.kind]), t(KIND[b.kind])) || byName(a.name, b.name)
  const [x, y] = s.key === 'value' ? [cur(a), cur(b)] : [a[s.key], b[s.key]]
  if (x === null || y === null) return Number(x === null) - Number(y === null)
  return d * (x - y)
}

export default function Sensors() {
  const { t } = useI18n()
  const every = useConfig()?.intervalMs ?? 1000
  const q = useApi('sensors.list', undefined, { every })
  const [find, setFind] = useState('')
  const [filter, setFilter] = useState<Filter>('all')
  const [sort, setSort] = useState<Sort<Key> | null>(null)
  const [selected, setSelected] = useState<string | null>(() => intentStore.get())
  const [sources, setSources] = useState(false)

  useEffect(() => intentStore.set(null), [])

  const groups = useMemo((): Group[] => {
    const f = fold(find)
    const rows = (q.data ?? []).filter((r) => matches(r.kind, filter) && fold(`${r.name} ${r.hw} ${t(KIND[r.kind])}`).includes(f))
    if (sort) return [{ hw: null, rows: [...rows].sort((a, b) => compare(a, b, sort)) }]
    const by = new Map<string, SensorRow[]>()
    for (const r of rows) {
      const g = by.get(r.hw)
      if (g) g.push(r)
      else by.set(r.hw, [r])
    }
    return [...by].map(([hw, rows]) => ({ hw, rows }))
  }, [q.data, find, filter, sort, t])

  const picked = q.data?.find((r) => r.id === selected)
  const total = groups.reduce((n, g) => n + g.rows.length, 0)
  const [most, end] = useGrowing(total)
  const head = { sort, onSort: setSort }

  return (
    <Page
      title={t('nav.hw.sensors.title')}
      subtitle={t('sensors.subtitle')}
      action={
        <>
          <Button icon={Settings2} onClick={() => setSources((v) => !v)} aria-expanded={sources}>
            {t('sensors.sources')}
          </Button>
          <Button icon={RotateCcw} onClick={() => void api('sensors.reset').then(q.refresh)}>
            {t('sensors.reset')}
          </Button>
        </>
      }
    >
      {sources && <Providers />}
      <div className="flex flex-wrap items-center gap-3">
        <SearchInput value={find} onChange={setFind} placeholder={t('sensors.search')} className="w-64" />
        <Segmented label={t('sensors.kind')} options={labeled(FILTERS)} value={filter} onChange={setFilter} />
        <span className="num ml-auto text-[13px] text-mute">{t('sensors.count', { n: total })}</span>
      </div>

      {picked && <History row={picked} every={every} onClose={() => setSelected(null)} />}

      <Card>
        <Resolve q={q}>
          {() =>
            total === 0 ? (
              <Empty title={t('sensors.none')}>{t('sensors.noneHint')}</Empty>
            ) : (
              <Table end={end}>
                <thead>
                  <tr>
                    <SortTh k="name" {...head}>
                      {t('sensors.sensor')}
                    </SortTh>
                    <SortTh k="kind" {...head}>
                      {t('common.type')}
                    </SortTh>
                    <SortTh k="value" right {...head}>
                      {t('common.current')}
                    </SortTh>
                    <SortTh k="min" right {...head}>
                      {t('sensors.min')}
                    </SortTh>
                    <SortTh k="max" right {...head}>
                      {t('sensors.max')}
                    </SortTh>
                  </tr>
                </thead>
                {firsts(groups, most).map((g) => (
                  <tbody key={g.hw ?? 'all'}>
                    {g.hw && (
                      <tr>
                        <th colSpan={5} scope="rowgroup" className="border-b border-line-soft pt-4 pb-1.5 text-left text-[13px] font-semibold">
                          {g.hw}
                        </th>
                      </tr>
                    )}
                    {g.rows.map((r) => (
                      <Tr key={r.id} selected={r.id === selected} onClick={() => setSelected(r.id === selected ? null : r.id)}>
                        <Td grow className={cn(g.hw && 'first:pl-3')}>
                          <button type="button" className="text-left" aria-pressed={r.id === selected} data-tip={t('sensors.source', { name: r.source })}>
                            {r.name}
                          </button>
                          {!g.hw && <span className="ml-2 text-[12px] text-mute">{r.hw}</span>}
                        </Td>
                        <Td className="text-mute">{t(KIND[r.kind])}</Td>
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

/** Even at the slowest pace, more than this between two readings is time without any. */
const GAP_MS = 25_000

function History({ row, every, onClose }: { row: SensorRow; every: number; onClose: () => void }) {
  const { t } = useI18n()
  const q = useApi('sensors.history', { ids: [row.id] }, { every })
  return (
    <Card
      title={row.name}
      subtitle={t('sensors.from', { hw: row.hw, source: row.source })}
      action={
        <>
          <span className="num text-[13px] text-mute">
            {t('sensors.minLower')} <span className="text-ink">{sensorNum(row, row.min)}</span> {t('sensors.maxLower')} <span className="text-ink">{sensorNum(row, row.max)}</span>
          </span>
          {/* The words that take the place of a number have the size of words. */}
          <span className={cn('font-semibold', row.value.state === 'available' && 'text-[22px]')}>
            <SensorText value={row.value} format={(v) => sensorNum(row, v)} />
          </span>
          <IconButton icon={X} label={t('sensors.closeChart')} onClick={onClose} />
        </>
      }
    >
      <LineChart
        times={q.data?.times ?? []}
        series={[{ id: row.id, label: row.name, values: q.data?.values[0] ?? [], area: true }]}
        label={t('sensors.history', { name: row.name })}
        height={180}
        unit={row.unit}
        digits={digits[row.kind]}
        maxGap={GAP_MS}
      />
    </Card>
  )
}

const STATE: Record<ProviderStatus['state'], { label: PlainKey; tone: BadgeTone }> = {
  active: { label: 'sensors.active', tone: 'ok' },
  requires_admin: { label: 'sensor.requiresAdminShort', tone: 'neutral' },
  missing_component: { label: 'sensors.missing', tone: 'warn' },
  not_present: { label: 'sensors.absent', tone: 'neutral' },
  failed: { label: 'sensors.failed', tone: 'crit' },
}

function Providers() {
  const { t } = useI18n()
  const q = useApi('sensors.providers', undefined, { every: 5000 })
  return (
    <Card title={t('sensors.sources')} subtitle={t('sensors.sourcesHint')}>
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
                    {t('common.restartAsAdmin')}
                  </Button>
                )}
                <Badge tone={STATE[p.state].tone}>{t(STATE[p.state].label)}</Badge>
              </li>
            ))}
          </ul>
        )}
      </Resolve>
    </Card>
  )
}
