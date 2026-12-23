import { CloudDownload, Cpu, Microchip } from 'lucide-react'
import { useMemo, useState, type ReactNode } from 'react'
import { Badge, Button, Card, cn, Empty, IconButton, Page, Resolve, SearchInput, Segmented, SettingRow, SortTh, Table, Td, TextInput, Th, Tr, type Sort } from '@/components/ui'
import { setConfig, useConfig } from '@/lib/app'
import { fold, num } from '@/lib/format'
import { api, errorText, useApi } from '@/lib/ipc'
import { persisted, useStore } from '@/lib/store'
import { toast } from '@/lib/toast'
import type { Config, Estimate, EstimateOptions, Genre, Quality, Resolution } from '@/types/ipc'

const RESOLUTIONS: { value: Resolution; label: string }[] = [
  { value: '1080p', label: '1080p' },
  { value: '1440p', label: '1440p' },
  { value: '4k', label: '4K' },
]
const QUALITIES: { value: Quality; label: string }[] = [
  { value: 'low', label: 'Baixo' },
  { value: 'medium', label: 'Médio' },
  { value: 'high', label: 'Alto' },
  { value: 'ultra', label: 'Ultra' },
]
const GENRES: { value: Genre | 'all'; label: string }[] = [
  { value: 'all', label: 'Todos' },
  { value: 'competitive', label: 'Competitivos' },
  { value: 'aaa', label: 'AAA' },
  { value: 'open', label: 'Mundo aberto' },
  { value: 'sim', label: 'Corrida e simulação' },
]

/** `null` = o hardware deste PC. */
const prefs = persisted('estimate', {
  cpu: null as string | null,
  gpu: null as string | null,
  resolution: '1080p' as Resolution,
  quality: 'high' as Quality,
  genre: 'all' as Genre | 'all',
})

export default function EstimatePage() {
  const options = useApi('estimate.options')
  return (
    <Page title="FPS estimado" subtitle="Quanto os jogos populares devem render com a sua CPU e a sua GPU">
      <Resolve q={options}>{(o) => <Content o={o} />}</Resolve>
    </Page>
  )
}

function Content({ o }: { o: EstimateOptions }) {
  const p = useStore(prefs)
  const set = (patch: Partial<typeof p>) => prefs.set((v) => ({ ...v, ...patch }))
  // Um modelo salvo que saiu da base volta para o hardware deste PC.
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
          <Segmented label="Resolução" options={RESOLUTIONS} value={p.resolution} onChange={(resolution) => set({ resolution })} />
          <Segmented label="Qualidade" options={QUALITIES} value={p.quality} onChange={(quality) => set({ quality })} />
          {other && (
            <span className="ml-auto flex items-center gap-3 text-[13px] text-mute">
              {o.cpu.known && o.gpu.known ? 'Simulando outro hardware' : 'Modelos escolhidos por você'}
              <Button size="sm" onClick={() => set({ cpu: null, gpu: null })}>
                Voltar ao meu PC
              </Button>
            </span>
          )}
        </div>
      </Card>
      {ready ? <Games cpu={cpu ?? o.cpu.known!} gpu={gpu ?? o.gpu.known!} own={!gpu} /> : <Card><Empty icon={Microchip} title="Escolha o modelo mais parecido">Seu hardware ainda não está na base local. Selecione acima a CPU e a GPU mais próximas das suas.</Empty></Card>}
    </>
  )
}

function Hardware({ icon: Icon, label, mine, list, value, onChange }: { icon: typeof Cpu; label: string; mine: { name: string; known: string | null }; list: string[]; value: string | null; onChange: (v: string | null) => void }) {
  return (
    <label className="block min-w-0">
      <span className="mb-1.5 flex items-center gap-2 text-[13px] text-mute">
        <Icon size={15} strokeWidth={1.8} aria-hidden />
        {label}
      </span>
      <select
        value={value ?? ''}
        onChange={(e) => onChange(e.target.value || null)}
        className="h-10 w-full rounded-lg border border-line bg-track px-3 text-[14px] text-ink hover:border-line-strong [&>option]:bg-raised"
      >
        <option value="">{mine.known ? `Este PC: ${mine.known}` : `Escolha o modelo mais parecido com ${mine.name || 'o seu'}`}</option>
        {list.map((n) => (
          <option key={n} value={n}>
            {n}
          </option>
        ))}
      </select>
    </label>
  )
}

type Key = 'name' | 'fps'
type Online = Record<string, { avg: number; low1: number | null } | 'busy'>

function Games({ cpu, gpu, own }: { cpu: string; gpu: string; own: boolean }) {
  const p = useStore(prefs)
  const c = useConfig()
  const set = (patch: Partial<typeof p>) => prefs.set((v) => ({ ...v, ...patch }))
  const [text, setText] = useState('')
  const [sort, setSort] = useState<Sort<Key>>({ key: 'fps', desc: true })
  // Placa instalada: o backend usa a memória de vídeo real dela.
  const q = useApi('estimate.table', { cpu, gpu: own ? null : gpu, resolution: p.resolution, quality: p.quality })
  const monitors = useApi('peripherals.monitors')
  const hz = monitors.data?.find((m) => m.primary)?.current.hz ?? 0
  const [online, setOnline] = useState<Online>({})

  const rows = useMemo(() => {
    const t = fold(text.trim())
    const l = (q.data ?? []).filter((g) => (p.genre === 'all' || g.genre === p.genre) && fold(g.name).includes(t))
    const dir = sort.desc ? -1 : 1
    return l.sort((a, b) => dir * (sort.key === 'fps' ? a.fps - b.fps || b.name.localeCompare(a.name) : a.name.localeCompare(b.name)))
  }, [q.data, text, p.genre, sort])

  // A maior faixa da lista ocupa a trilha toda, sem deixar um jogo muito leve espremer os outros.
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

  return (
    <>
      <Card>
        <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
          <SearchInput className="w-64" value={text} onChange={setText} placeholder="Buscar jogo" />
          <Segmented label="Gênero" options={GENRES} value={p.genre} onChange={(genre) => set({ genre })} />
        </div>
        <Resolve q={q}>
          {() =>
            rows.length === 0 ? (
              <Empty title="Nenhum jogo com este filtro">Tente outro nome ou gênero.</Empty>
            ) : (
              <Table>
                <thead>
                  <tr>
                    <SortTh k="name" sort={sort} onSort={setSort}>
                      Jogo
                    </SortTh>
                    <SortTh k="fps" sort={sort} onSort={setSort} right>
                      FPS médio
                    </SortTh>
                    <Th className="w-[34%]">{hz > 1 ? `Faixa provável. O traço marca os ${num(hz)} Hz do seu monitor` : 'Faixa provável. O traço marca 60 FPS'}</Th>
                    <Th>Quem limita</Th>
                    {canAsk && <Th right>HowManyFPS</Th>}
                  </tr>
                </thead>
                <tbody>
                  {rows.map((g) => (
                    <Tr key={g.id}>
                      <Td className="font-medium">{g.name}</Td>
                      <Td right className={cn('text-[15px] font-semibold', g.fps < 30 ? 'text-crit' : g.fps < 60 && g.limit !== 'game' ? 'text-warn' : '')}>
                        {num(g.fps)}
                      </Td>
                      <Td>
                        <Range g={g} scale={scale} mark={mark} />
                      </Td>
                      <Td className="whitespace-nowrap text-mute">
                        {g.limit === 'game' ? `Jogo, em ${g.lock} FPS` : g.limit.toUpperCase()}
                        {g.vram && (
                          <span className="ml-2">
                            <Badge tone="warn" tip="Este preset pede mais memória de vídeo do que a placa tem. Reduza a qualidade das texturas para evitar engasgos.">
                              Pouca VRAM
                            </Badge>
                          </span>
                        )}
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
          São estimativas por faixa de hardware, calculadas neste PC a partir de comparativos públicos. Não são medições. Consideram a resolução nativa, sem DLSS, FSR, geração de quadros ou ray tracing opcional. Abaixo de 60 FPS o número aparece em amarelo; abaixo de 30, em vermelho.
        </p>
      </Card>
      {c && <OnlineSetup c={c} />}
    </>
  )
}

/** Trilha cheia até o mínimo provável e translúcida até o máximo, com um traço na frequência do monitor. */
function Range({ g, scale, mark }: { g: Estimate; scale: number; mark: number }) {
  const at = (v: number) => Math.min(100, (v / scale) * 100)
  const [a, b] = [at(g.low), at(g.high)]
  return (
    <div className="flex items-center gap-3">
      <div className="relative h-2.5 min-w-24 flex-1">
        <div className="flex h-full overflow-hidden rounded-full border border-line-soft bg-track">
          <span className="bg-fill" style={{ width: `${a}%` }} />
          <span className="bg-fill/40" style={{ width: `${b - a}%` }} />
        </div>
        {mark < scale && <span className="absolute -inset-y-1 w-px bg-ink/70" style={{ left: `${at(mark)}%` }} />}
      </div>
      <span className="num w-20 shrink-0 text-right text-mute">{g.low === g.high ? num(g.low) : `${num(g.low)} a ${num(g.high)}`}</span>
    </div>
  )
}

function OnlineCell({ r, onAsk, name }: { r: Online[string] | undefined; onAsk: () => void; name: string }): ReactNode {
  if (r === 'busy') return <span className="text-mute">Consultando</span>
  if (r) return `${num(r.avg)} FPS${r.low1 === null ? '' : `, 1% low ${num(r.low1)}`}`
  return <IconButton icon={CloudDownload} label={`Consultar ${name} no HowManyFPS`} onClick={onAsk} />
}

function OnlineSetup({ c }: { c: Config }) {
  const [url, setUrl] = useState(c.howmanyfpsUrl)
  const [key, setKey] = useState(c.howmanyfpsKey)
  const changed = url.trim() !== c.howmanyfpsUrl || key.trim() !== c.howmanyfpsKey
  const active = Boolean(c.howmanyfpsKey && c.howmanyfpsUrl)
  const bad = url.trim() !== '' && !/^https:\/\/\S+$/.test(url.trim())
  return (
    <Card
      title="Consulta online opcional"
      subtitle="Com uma chave do HowManyFPS, você compara a estimativa com a base deles, um jogo por vez. A chave é pedida no site howmanyfps.com/developer-api."
      action={active && <Badge tone="ok">Ativa</Badge>}
    >
      <SettingRow title="Endereço da API" hint={bad ? 'O endereço precisa começar com https://.' : 'Enviado pelo HowManyFPS junto com a chave.'}>
        <TextInput className="w-96" aria-label="Endereço da API" placeholder="https://" value={url} onChange={(e) => setUrl(e.target.value)} />
      </SettingRow>
      <SettingRow title="Chave" hint="Fica guardada só neste PC.">
        <TextInput className="w-96" type="password" aria-label="Chave da API" value={key} onChange={(e) => setKey(e.target.value)} />
      </SettingRow>
      <SettingRow title="Formato da autenticação" hint="Use o que estiver nas instruções recebidas.">
        <Segmented
          label="Formato da autenticação"
          value={c.howmanyfpsAuth}
          onChange={(howmanyfpsAuth) => void setConfig({ howmanyfpsAuth })}
          options={[
            { value: 'bearer', label: 'Authorization: Bearer' },
            { value: 'x-api-key', label: 'X-API-Key' },
          ]}
        />
        <Button variant="primary" disabled={!changed || bad} onClick={() => void setConfig({ howmanyfpsUrl: url.trim(), howmanyfpsKey: key.trim() })}>
          Salvar
        </Button>
      </SettingRow>
      <p className="mt-3 text-[13px] text-mute">Ao consultar, seguem apenas os modelos da CPU e da GPU, o jogo, a resolução e a qualidade. Sem clique, nada é enviado.</p>
    </Card>
  )
}
