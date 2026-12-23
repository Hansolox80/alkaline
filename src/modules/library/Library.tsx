import { FolderOpen, Gamepad2, Play, RefreshCw, SlidersHorizontal, Trash2 } from 'lucide-react'
import { useEffect, useMemo, useState } from 'react'
import { ask, Badge, Button, Card, Checkbox, cn, Empty, IconButton, Note, Page, Resolve, SearchInput, Segmented, SortTh, Stat, Table, Td, Tr, type Sort } from '@/components/ui'
import { ago, fold, num, plural, size } from '@/lib/format'
import { api, errorText, useApi } from '@/lib/ipc'
import { go } from '@/lib/nav'
import { useNow } from '@/lib/telemetry'
import { toast } from '@/lib/toast'
import type { Game, GameDetail, GameSizes, StoreId } from '@/types/ipc'

const STORES: Record<StoreId, string> = {
  steam: 'Steam',
  epic: 'Epic Games',
  gog: 'GOG',
  ea: 'EA app',
  ubisoft: 'Ubisoft Connect',
  rockstar: 'Rockstar',
  battlenet: 'Battle.net',
  riot: 'Riot',
  roblox: 'Roblox',
  xbox: 'Xbox',
}

type Key = 'name' | 'size' | 'played'

export default function LibraryPage() {
  const q = useApi('library.list')
  const [measuring, setMeasuring] = useState(true)
  const sizes = useApi('library.status', undefined, { every: measuring ? 700 : undefined })
  const { refresh: refreshSizes } = sizes
  const [store, setStore] = useState<StoreId | 'all'>('all')
  const [text, setText] = useState('')
  const [sort, setSort] = useState<Sort<Key>>({ key: 'size', desc: true })
  const [chosen, setChosen] = useState<string | null>(null)
  const now = useNow(60_000)

  // Mede as pastas só enquanto esta tela está aberta.
  const ready = q.data !== undefined
  useEffect(() => {
    if (!ready) return
    void api('library.measure')
      .then(refreshSizes)
      .catch((e: unknown) => toast.error(errorText(e)))
    return () => void api('library.stop').catch(() => undefined)
  }, [ready, refreshSizes])
  const running = sizes.data?.running ?? true
  if (running !== measuring) setMeasuring(running)

  const list = q.data ?? []
  const measured = (g: Game) => sizes.data?.sizes[g.id]?.bytes
  const bytes = (g: Game) => measured(g) ?? g.declared
  const stores = [...new Set(list.map((g) => g.store))]
  const rows = useMemo(() => {
    const t = fold(text.trim())
    const of = (g: Game) => (sort.key === 'size' ? (sizes.data?.sizes[g.id]?.bytes ?? g.declared ?? -1) : (g.lastPlayed ?? -1))
    const dir = sort.desc ? -1 : 1
    return list
      .filter((g) => (store === 'all' || g.store === store) && fold(g.name).includes(t))
      .sort((a, b) => dir * (sort.key === 'name' ? a.name.localeCompare(b.name) : of(a) - of(b) || b.name.localeCompare(a.name)))
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [q.data, sizes.data, store, text, sort])
  const game = list.find((g) => g.id === chosen) ?? null
  const total = rows.reduce((t, g) => t + (bytes(g) ?? 0), 0)

  const measure = async (force: boolean) => {
    await api('library.measure', { force }).catch(() => undefined)
    await refreshSizes()
  }
  return (
    <Page
      title="Jogos e saves"
      subtitle="Tamanho real, pasta dos saves e limpeza segura de cada jogo instalado"
      action={
        <Button icon={RefreshCw} onClick={() => void q.refresh().then(() => measure(true))}>
          Procurar de novo
        </Button>
      }
    >
      <Resolve q={q} loading="Procurando jogos nas lojas instaladas">
        {() =>
          list.length === 0 ? (
            <Card>
              <Empty icon={Gamepad2} title="Nenhum jogo encontrado">
                O alkaline procura jogos instalados por Steam, Epic Games, GOG, EA app, Ubisoft Connect, Rockstar, Battle.net, Riot, Roblox e Xbox.
              </Empty>
            </Card>
          ) : (
            <div className="grid items-start gap-5 xl:grid-cols-[minmax(0,1.35fr)_minmax(0,1fr)]">
              <Card>
                <div className="mb-4 flex flex-wrap items-center gap-3">
                  <SearchInput className="w-56" value={text} onChange={setText} placeholder="Buscar jogo" />
                  {stores.length > 1 && <Segmented label="Loja" value={store} onChange={setStore} options={[{ value: 'all' as const, label: 'Todas' }, ...stores.map((s) => ({ value: s, label: STORES[s] }))]} />}
                </div>
                <Table className="max-h-[calc(100vh-330px)] min-h-[260px]">
                  <thead>
                    <tr>
                      <SortTh k="name" sort={sort} onSort={setSort}>
                        Jogo
                      </SortTh>
                      <SortTh k="played" sort={sort} onSort={setSort} right>
                        Última partida
                      </SortTh>
                      <SortTh k="size" sort={sort} onSort={setSort} right>
                        Tamanho
                      </SortTh>
                    </tr>
                  </thead>
                  <tbody>
                    {rows.map((g) => (
                      <Tr key={g.id} selected={g.id === chosen} onClick={() => setChosen(g.id)}>
                        <Td className="w-full max-w-0">
                          <button type="button" className="block w-full truncate text-left font-medium" onClick={() => setChosen(g.id)}>
                            {g.name}
                          </button>
                          <span className="text-[12.5px] text-mute">{STORES[g.store]}</span>
                        </Td>
                        <Td right className="text-mute">
                          {g.lastPlayed ? ago(g.lastPlayed, now) : '—'}
                        </Td>
                        <Td right>
                          {bytes(g) === null || bytes(g) === undefined ? '—' : size(bytes(g)!)}
                          {measured(g) === undefined && g.declared !== null && (
                            <span className="block text-[12px] text-mute" data-tip="Valor informado pela loja. A pasta ainda não foi medida.">
                              pela loja
                            </span>
                          )}
                        </Td>
                      </Tr>
                    ))}
                  </tbody>
                </Table>
                <p className="num mt-3 text-[13px] text-mute">
                  {plural(rows.length, 'jogo', 'jogos')}, {size(total)} no total.
                  {running && sizes.data?.current && ` Medindo ${sizes.data.current}.`}
                </p>
              </Card>
              {game ? <Detail key={game.id} g={game} measured={sizes.data?.sizes[game.id]} onCleaned={() => void measure(false)} /> : <Card><Empty icon={Gamepad2} title="Escolha um jogo">Os saves, a pasta de instalação e o que pode ser limpo aparecem aqui.</Empty></Card>}
            </div>
          )
        }
      </Resolve>
    </Page>
  )
}

const open = (target: string) => void api('app.reveal', { target }).catch((e: unknown) => toast.error(errorText(e)))

function Detail({ g, measured: m, onCleaned }: { g: Game; measured: GameSizes['sizes'][string] | undefined; onCleaned: () => void }) {
  const q = useApi('library.detail', { id: g.id })
  const launch = async () => {
    try {
      await api('library.launch', { id: g.id })
      toast.info(`Abrindo ${g.name}.`)
    } catch (e) {
      toast.error(errorText(e))
    }
  }
  return (
    <Card eyebrow={STORES[g.store]} title={g.name} action={q.data?.running && <Badge tone="ok">Aberto agora</Badge>}>
      <div className="flex flex-wrap gap-2">
        <Button variant="primary" icon={Play} tip={g.launch ? undefined : 'Esta loja não informa como iniciar o jogo. O alkaline abre o programa da pasta dele.'} onClick={() => void launch()}>
          Jogar
        </Button>
        <Button icon={FolderOpen} onClick={() => open(g.path)}>
          Pasta do jogo
        </Button>
        <Button icon={SlidersHorizontal} onClick={() => go('games.profiles', JSON.stringify({ name: g.name, game: g.id }))}>
          Criar perfil
        </Button>
      </div>
      <div className="mt-5 grid grid-cols-2 gap-6">
        <Stat label="Tamanho no disco" value={m ? size(m.bytes) : '—'} hint={!m ? 'Aguardando a medição' : m.workshop > 0 ? `${size(m.workshop)} da Oficina Steam` : plural(m.files, 'arquivo', 'arquivos')} />
        <Stat label="Informado pela loja" value={g.declared === null ? '—' : size(g.declared)} />
      </div>
      <p className="selectable mt-3 text-[12.5px] break-all text-mute">{g.path}</p>
      <div className="mt-5 border-t border-line-soft pt-5">
        <Resolve q={q} loading="Procurando saves e arquivos temporários">
          {(d) => (
            <>
              <Saves d={d} />
              <Junk g={g} d={d} onCleaned={() => void q.refresh().then(onCleaned)} />
            </>
          )}
        </Resolve>
      </div>
    </Card>
  )
}

function Saves({ d }: { d: GameDetail }) {
  return (
    <section>
      <h3 className="mb-2 font-medium">Saves e configurações</h3>
      {d.saves.length === 0 ? (
        <p className="text-[13px] text-mute">Nenhuma pasta reconhecida nos lugares comuns. Alguns jogos guardam tudo na nuvem ou dentro da própria pasta.</p>
      ) : (
        <ul className="flex flex-col">
          {d.saves.map((s) => (
            <li key={s.path} className="flex items-center gap-3 border-b border-line-soft py-2.5 last:border-0">
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2">
                  <span className="truncate text-[13px]" data-tip={s.path}>
                    {s.path}
                  </span>
                  {!s.certain && <Badge tip="A pasta foi encontrada pelo nome parecido. Confira antes de copiar ou apagar.">Provável</Badge>}
                </div>
                <div className="num text-[12.5px] text-mute">
                  {s.source}, {size(s.bytes)}, {plural(s.files, 'arquivo', 'arquivos')}
                  {s.modified > 0 && `, alterado ${ago(s.modified)}`}
                </div>
              </div>
              <IconButton icon={FolderOpen} label={`Abrir ${s.path}`} onClick={() => open(s.path)} />
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}

function Junk({ g, d, onCleaned }: { g: Game; d: GameDetail; onCleaned: () => void }) {
  const [off, setOff] = useState<Set<string>>(new Set())
  const [busy, setBusy] = useState(false)
  const [freed, setFreed] = useState<string | null>(null)
  const picked = d.junk.filter((j) => !off.has(j.id))
  const total = picked.reduce((t, j) => t + j.bytes, 0)
  const clean = async () => {
    const ok = await ask({
      title: `Liberar ${size(total)}?`,
      body: 'São registros, relatórios de falha e caches que o jogo recria sozinho. Os saves não são tocados. A primeira abertura depois da limpeza pode demorar um pouco mais.',
      confirm: 'Limpar',
    })
    if (!ok) return
    setBusy(true)
    try {
      const r = await api('library.clean', { id: g.id, items: picked.map((j) => j.id) })
      setFreed(`${size(r.bytes)} liberados em ${plural(r.files, 'arquivo', 'arquivos')}.${r.kept ? ` ${plural(r.kept, 'arquivo em uso foi mantido', 'arquivos em uso foram mantidos')}.` : ''}`)
      onCleaned()
    } catch (e) {
      toast.error(errorText(e))
    } finally {
      setBusy(false)
    }
  }
  return (
    <section className="mt-6">
      <h3 className="mb-2 font-medium">Pode ser limpo</h3>
      {freed && (
        <div className="mb-3" role="status">
          <Note>{freed}</Note>
        </div>
      )}
      {d.junk.length === 0 ? (
        <p className="text-[13px] text-mute">Nenhum registro, relatório de falha ou cache encontrado para este jogo.</p>
      ) : (
        <>
          <ul className="flex flex-col">
            {d.junk.map((j) => (
              <li key={j.id} className="flex items-center gap-3 border-b border-line-soft py-2.5 last:border-0">
                <Checkbox
                  label={j.title}
                  checked={!off.has(j.id)}
                  onChange={(on) =>
                    setOff((s) => {
                      const n = new Set(s)
                      if (on) n.delete(j.id)
                      else n.add(j.id)
                      return n
                    })
                  }
                />
                <div className="min-w-0 flex-1">
                  <div className="truncate">{j.title}</div>
                  <div className="truncate text-[12.5px] text-mute" data-tip={j.path}>
                    {j.path}
                  </div>
                </div>
                <span className={cn('num shrink-0 text-right', off.has(j.id) && 'text-mute')}>{size(j.bytes)}</span>
              </li>
            ))}
          </ul>
          <div className="mt-3 flex items-center justify-between gap-4">
            <span className="text-[13px] text-mute">{d.running ? 'Feche o jogo antes de limpar.' : `${num(picked.length)} de ${num(d.junk.length)} selecionados`}</span>
            <Button icon={Trash2} busy={busy} disabled={!picked.length || d.running} onClick={() => void clean()}>
              Limpar {size(total)}
            </Button>
          </div>
        </>
      )}
    </section>
  )
}
