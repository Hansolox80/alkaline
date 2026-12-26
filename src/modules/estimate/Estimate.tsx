import { CloudDownload, Cpu, Microchip } from 'lucide-react'
import { useMemo, useState, type ReactNode } from 'react'
import { Badge, Button, Card, cn, Empty, IconButton, Page, Resolve, SearchInput, Segmented, Select, SettingRow, SortTh, Table, Td, TextInput, Th, Tr, useGrowing, type Sort } from '@/components/ui'
import { labeled, useI18n, type PlainKey } from '@/i18n'
import { setConfig, useConfig } from '@/lib/app'
import { byName, fold, num } from '@/lib/format'
import { api, errorText, useApi } from '@/lib/ipc'
import { topHz } from '@/lib/monitor'
import { persisted, useStore } from '@/lib/store'
import { toast } from '@/lib/toast'
import type { Config, Detected, Estimate, EstimateOptions, Genre, Quality, Resolution } from '@/types/ipc'

const RESOLUTIONS: { value: Resolution; label: string }[] = [
  { value: '1080p', label: '1080p' },
  { value: '1440p', label: '1440p' },
  { value: '4k', label: '4K' },
]
const QUALITIES: { value: Quality; label: PlainKey }[] = [
  { value: 'low', label: 'estimate.low' },
  { value: 'medium', label: 'estimate.medium' },
  { value: 'high', label: 'estimate.high' },
  { value: 'ultra', label: 'estimate.ultra' },
]
const GENRES: { value: Genre | 'all'; label: PlainKey }[] = [
  { value: 'all', label: 'common.all' },
  { value: 'competitive', label: 'estimate.competitive' },
  { value: 'aaa', label: 'estimate.aaa' },
  { value: 'open', label: 'estimate.open' },
  { value: 'sim', label: 'estimate.sim' },
]

/** `null` = the hardware of this PC. */
const prefs = persisted('estimate', {
  cpu: null as string | null,
  gpu: null as string | null,
  resolution: '1080p' as Resolution,
  quality: 'high' as Quality,
  genre: 'all' as Genre | 'all',
})

export default function EstimatePage() {
  const { t } = useI18n()
  const options = useApi('estimate.options')
  return (
    <Page title={t('nav.games.fps.title')} subtitle={t('estimate.subtitle')}>
      <Resolve q={options}>{(o) => <Content o={o} />}</Resolve>
    </Page>
  )
}

function Content({ o }: { o: EstimateOptions }) {
  const { t } = useI18n()
  const p = useStore(prefs)
  const set = (patch: Partial<typeof p>) => prefs.set((v) => ({ ...v, ...patch }))
  // A saved model that left the database goes back to the hardware of this PC.
  const cpu = p.cpu && o.cpus.includes(p.cpu) ? p.cpu : null
  const gpu = p.gpu && o.gpus.includes(p.gpu) ? p.gpu : null
  const ready = Boolean((cpu ?? o.cpu.known) && (gpu ?? o.gpu.known))
  const other = cpu !== null || gpu !== null
  return (
    <>
      <Card>
        <div className="grid gap-5 lg:grid-cols-2">
          <Hardware icon={Cpu} label="CPU" mine={o.cpu} list={o.cpus} value={cpu} onChange={(cpu) => set({ cpu })} />
          <Hardware icon={Microchip} label="GPU" mine={o.gpu} list={o.gpus} value={gpu} onChange={(gpu) => set({ gpu })} />
        </div>
        <div className="mt-4 flex flex-wrap items-center gap-x-6 gap-y-3">
          <Segmented label={t('system.resolution')} options={RESOLUTIONS} value={p.resolution} onChange={(resolution) => set({ resolution })} />
          <Segmented label={t('estimate.quality')} options={labeled(QUALITIES)} value={p.quality} onChange={(quality) => set({ quality })} />
          {other && (
            <span className="ml-auto flex items-center gap-3 text-[13px] text-mute">
              {o.cpu.known && o.gpu.known ? t('estimate.simulating') : t('estimate.chosen')}
              <Button size="sm" onClick={() => set({ cpu: null, gpu: null })}>
                {t('estimate.backToMine')}
              </Button>
            </span>
          )}
        </div>
      </Card>
      {ready ? <Games cpu={cpu ?? o.cpu.known!} gpu={gpu ?? o.gpu.known!} own={{ cpu: !cpu, gpu: !gpu }} /> : <Card><Empty icon={Microchip} title={t('estimate.pickModel')}>{t('estimate.pickModelHint')}</Empty></Card>}
    </>
  )
}

function Hardware({ icon: Icon, label, mine, list, value, onChange }: { icon: typeof Cpu; label: string; mine: Detected; list: string[]; value: string | null; onChange: (v: string | null) => void }) {
  const { t } = useI18n()
  return (
    <div className="min-w-0">
      <div className="mb-1.5 flex items-center gap-2 text-[13px] text-mute">
        <Icon size={15} strokeWidth={1.8} aria-hidden />
        {label}
      </div>
      <Select
        className="w-full"
        label={label}
        value={value ?? ''}
        onChange={(v) => onChange(v || null)}
        options={[
          { value: '', label: mine.known ? t('estimate.thisPc', { name: mine.known }) : t('estimate.pickLike', { name: mine.name || t('estimate.yours') }) },
          ...list.map((n) => ({ value: n, label: n })),
        ]}
      />
      {mine.loose && value === null && <span className="mt-1.5 block text-[12.5px] leading-snug text-mute">{t('estimate.looseMatch')}</span>}
    </div>
  )
}

type Key = 'name' | 'fps'
type Online = Record<string, { avg: number; low1: number | null } | 'busy'>

function Games({ cpu, gpu, own }: { cpu: string; gpu: string; own: { cpu: boolean; gpu: boolean } }) {
  const { t } = useI18n()
  const p = useStore(prefs)
  const c = useConfig()
  const set = (patch: Partial<typeof p>) => prefs.set((v) => ({ ...v, ...patch }))
  const [text, setText] = useState('')
  const [sort, setSort] = useState<Sort<Key>>({ key: 'fps', desc: true })
  // Hardware of this PC: the backend uses the real video memory, and knows when the match is only approximate.
  const q = useApi('estimate.table', { cpu: own.cpu ? null : cpu, gpu: own.gpu ? null : gpu, resolution: p.resolution, quality: p.quality })
  const monitors = useApi('peripherals.monitors')
  const primary = monitors.data?.find((m) => m.primary)
  const hz = primary ? topHz(primary) : 0
  const [online, setOnline] = useState<Online>({})

  const rows = useMemo(() => {
    const t = fold(text.trim())
    const l = (q.data ?? []).filter((g) => (p.genre === 'all' || g.genre === p.genre) && fold(g.name).includes(t))
    const dir = sort.desc ? -1 : 1
    return l.sort((a, b) => dir * (sort.key === 'fps' ? a.fps - b.fps || byName(b.name, a.name) : byName(a.name, b.name)))
  }, [q.data, text, p.genre, sort])

  const [most, end] = useGrowing(rows.length)

  // The widest range in the list takes up the whole track, without letting a very light game squeeze the others.
  const mark = hz > 1 ? hz : 60
  const scale = Math.max(mark, Math.min(mark * 3, Math.max(0, ...rows.map((g) => g.high))))

  const key = (g: Estimate) => [g.id, cpu, gpu, p.resolution, p.quality].join('|')
  const ask = async (g: Estimate) => {
    const k = key(g)
    setOnline((o) => ({ ...o, [k]: 'busy' }))
    try {
      const r = await api('estimate.online', { cpu, gpu, game: g.id, resolution: p.resolution, quality: p.quality })
      setOnline((o) => ({ ...o, [k]: r }))
    } catch (e) {
      setOnline(({ [k]: _, ...rest }) => rest)
      toast.error(errorText(e))
    }
  }
  const canAsk = Boolean(c?.howmanyfpsKey && c.howmanyfpsUrl)
  // In a narrow window, the answers of the website take the place of the bars, and the names stay whole.
  const bar = canAsk ? 'max-[1199px]:hidden' : ''

  return (
    <>
      <Card>
        <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
          <SearchInput className="w-64" value={text} onChange={setText} placeholder={t('estimate.search')} />
          <Segmented label={t('estimate.genre')} options={labeled(GENRES)} value={p.genre} onChange={(genre) => set({ genre })} />
        </div>
        <Resolve q={q}>
          {() =>
            rows.length === 0 ? (
              <Empty title={t('estimate.none')}>{t('estimate.noneHint')}</Empty>
            ) : (
              <Table end={end}>
                <thead>
                  <tr>
                    <SortTh k="name" sort={sort} onSort={setSort}>
                      {t('common.game')}
                    </SortTh>
                    <SortTh k="fps" sort={sort} onSort={setSort} right>
                      {t('estimate.likely')}
                    </SortTh>
                    <Th className={bar}>{t('estimate.range')}</Th>
                    <Th>{t('estimate.limiter')}</Th>
                    {canAsk && <Th right>HowManyFPS</Th>}
                  </tr>
                </thead>
                <tbody>
                  {rows.slice(0, most).map((g) => (
                    <Tr key={g.id}>
                      <Td grow className="font-medium">
                        {g.name}
                      </Td>
                      <Td right className={cn('whitespace-nowrap font-semibold', g.fps < 30 ? 'text-crit' : g.fps < 60 && g.limit !== 'game' ? 'text-warn' : '')}>
                        {g.low === g.high ? num(g.low) : t('estimate.rangeText', { low: num(g.low), high: num(g.high) })}
                      </Td>
                      <Td className={bar}>
                        <Range g={g} scale={scale} mark={mark} />
                      </Td>
                      <Td className="whitespace-nowrap text-mute">
                        <span className="flex items-center gap-2">
                          {g.limit === 'game' ? t('estimate.gameLock', { n: g.lock ?? 0 }) : g.limit.toUpperCase()}
                          {g.vram && (
                            <Badge tone="warn" tip={t('estimate.lowVramTip')}>
                              {t('estimate.lowVram')}
                            </Badge>
                          )}
                        </span>
                      </Td>
                      {canAsk && (
                        <Td right>
                          <OnlineCell r={online[key(g)]} onAsk={() => void ask(g)} name={g.name} />
                        </Td>
                      )}
                    </Tr>
                  ))}
                </tbody>
              </Table>
            )
          }
        </Resolve>
        <p className="mt-4 text-[13px] text-mute">
          {hz > 1 ? t('estimate.rangeHz', { hz: num(hz) }) : t('estimate.range60')} {t('estimate.disclaimer')}
        </p>
      </Card>
      {c && <OnlineSetup c={c} />}
    </>
  )
}

/** Solid track up to the likely minimum and translucent up to the maximum, with a mark at the monitor's refresh rate. */
function Range({ g, scale, mark }: { g: Estimate; scale: number; mark: number }) {
  const at = (v: number) => Math.min(100, (v / scale) * 100)
  const [a, b] = [at(g.low), at(g.high)]
  return (
    <div className="relative h-2.5 w-24 min-[1200px]:w-64 min-[1600px]:w-96">
      <div className="flex h-full overflow-hidden rounded-full border border-line-soft bg-track">
        <span className="bg-fill" style={{ width: `${a}%` }} />
        <span className="bg-fill/40" style={{ width: `${b - a}%` }} />
      </div>
      {mark < scale && <span className="absolute -inset-y-1 w-px bg-ink/70" style={{ left: `${at(mark)}%` }} />}
    </div>
  )
}

function OnlineCell({ r, onAsk, name }: { r: Online[string] | undefined; onAsk: () => void; name: string }): ReactNode {
  const { t } = useI18n()
  if (r === 'busy') return <span className="text-mute">{t('estimate.asking')}</span>
  if (r) return `${num(r.avg)} FPS${r.low1 === null ? '' : `, 1% low ${num(r.low1)}`}`
  return <IconButton icon={CloudDownload} label={t('estimate.ask', { name })} onClick={onAsk} />
}

function OnlineSetup({ c }: { c: Config }) {
  const { t } = useI18n()
  const [url, setUrl] = useState(c.howmanyfpsUrl)
  const [key, setKey] = useState(c.howmanyfpsKey)
  const changed = url.trim() !== c.howmanyfpsUrl || key.trim() !== c.howmanyfpsKey
  const active = Boolean(c.howmanyfpsKey && c.howmanyfpsUrl)
  const bad = url.trim() !== '' && !/^https:\/\/\S+$/.test(url.trim())
  return (
    <Card
      title={t('estimate.online')}
      subtitle={t('estimate.onlineHint')}
      action={active && <Badge tone="ok">{t('estimate.onlineOn')}</Badge>}
    >
      <SettingRow title={t('estimate.apiUrl')} hint={bad ? t('estimate.apiUrlBad') : t('estimate.apiUrlHint')}>
        <TextInput className="w-96" aria-label={t('estimate.apiUrl')} placeholder="https://" value={url} onChange={(e) => setUrl(e.target.value)} />
      </SettingRow>
      <SettingRow title={t('estimate.key')} hint={t('estimate.keyHint')}>
        <TextInput className="w-96" type="password" aria-label={t('estimate.keyLabel')} value={key} onChange={(e) => setKey(e.target.value)} />
      </SettingRow>
      <SettingRow title={t('estimate.auth')} hint={t('estimate.authHint')}>
        <Segmented
          label={t('estimate.auth')}
          value={c.howmanyfpsAuth}
          onChange={(howmanyfpsAuth) => void setConfig({ howmanyfpsAuth })}
          options={[
            { value: 'bearer', label: 'Authorization: Bearer' },
            { value: 'x-api-key', label: 'X-API-Key' },
          ]}
        />
        <Button variant="primary" disabled={!changed || bad} onClick={() => void setConfig({ howmanyfpsUrl: url.trim(), howmanyfpsKey: key.trim() })}>
          {t('common.save')}
        </Button>
      </SettingRow>
      <p className="mt-3 text-[13px] text-mute">{t('estimate.privacy')}</p>
    </Card>
  )
}
