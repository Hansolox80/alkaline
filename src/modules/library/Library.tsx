import { FolderOpen, Gamepad2, Play, RefreshCw, SlidersHorizontal, Trash2 } from 'lucide-react'
import { useEffect, useMemo, useState } from 'react'
import { ask, Badge, Button, Card, Checkbox, cn, Empty, IconButton, Note, Page, Resolve, SearchInput, Select, SortTh, Stat, Stats, Table, Td, Tr, useGrowing, type Sort } from '@/components/ui'
import { useI18n } from '@/i18n'
import { ago, byName, fold, num, size } from '@/lib/format'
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
  const { t } = useI18n()
  const q = useApi('library.list')
  const [measuring, setMeasuring] = useState(true)
  const sizes = useApi('library.status', undefined, { every: measuring ? 700 : undefined })
  const { refresh: refreshSizes } = sizes
  const [store, setStore] = useState<StoreId | 'all'>('all')
  const [text, setText] = useState('')
  const [sort, setSort] = useState<Sort<Key>>({ key: 'size', desc: true })
  const [chosen, setChosen] = useState<string | null>(null)
  const now = useNow(60_000)

  // Measures the folders only while this screen is open.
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
      .sort((a, b) => dir * (sort.key === 'name' ? byName(a.name, b.name) : of(a) - of(b) || byName(b.name, a.name)))
  }, [q.data, sizes.data, store, text, sort])
  const game = list.find((g) => g.id === chosen) ?? null
  const total = rows.reduce((t, g) => t + (bytes(g) ?? 0), 0)
  const [most, end] = useGrowing(rows.length)

  const measure = async (force: boolean) => {
    await api('library.measure', { force }).catch(() => undefined)
    await refreshSizes()
  }
  return (
    <Page
      title={t('nav.games.library.title')}
      subtitle={t('library.subtitle')}
      action={
        <Button icon={RefreshCw} onClick={() => void q.refresh().then(() => measure(true))}>
          {t('library.again')}
        </Button>
      }
    >
      <Resolve q={q} loading={t('library.loading')}>
        {() =>
          list.length === 0 ? (
            <Card>
              <Empty icon={Gamepad2} title={t('library.none')}>
                {t('library.noneHint')}
              </Empty>
            </Card>
          ) : (
            <div className="grid gap-5 xl:grid-cols-[minmax(0,1.35fr)_minmax(0,1fr)]">
              <Card>
                <div className="mb-4 flex flex-wrap items-center gap-3">
                  <SearchInput className="w-56" value={text} onChange={setText} placeholder={t('estimate.search')} />
                  {stores.length > 1 && <Select className="w-44" label={t('library.store')} value={store} onChange={setStore} options={[{ value: 'all' as const, label: t('library.allStores') }, ...stores.map((s) => ({ value: s, label: STORES[s] }))]} />}
                </div>
                <Table className="max-h-[calc(100vh-330px)] min-h-[260px]" end={end}>
                  <thead>
                    <tr>
                      <SortTh k="name" sort={sort} onSort={setSort}>
                        {t('common.game')}
                      </SortTh>
                      <SortTh k="played" sort={sort} onSort={setSort} right>
                        {t('library.lastPlayed')}
                      </SortTh>
                      <SortTh k="size" sort={sort} onSort={setSort} right>
                        {t('common.size')}
                      </SortTh>
                    </tr>
                  </thead>
                  <tbody>
                    {rows.slice(0, most).map((g) => (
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
                            <span className="block text-[12px] text-mute" data-tip={t('library.byStoreTip')}>
                              {t('library.byStore')}
                            </span>
                          )}
                        </Td>
                      </Tr>
                    ))}
                  </tbody>
                </Table>
                <p className="num mt-3 text-[13px] text-mute">
                  {t('library.total', { n: rows.length, size: size(total), current: running && sizes.data?.current ? t('library.measuring', { name: sizes.data.current }) : '' })}
                </p>
              </Card>
              {game ? <Detail key={game.id} g={game} measured={sizes.data?.sizes[game.id]} onCleaned={() => void measure(false)} /> : <Card><Empty icon={Gamepad2} title={t('library.pick')}>{t('library.pickHint')}</Empty></Card>}
            </div>
          )
        }
      </Resolve>
    </Page>
  )
}

const open = (target: string) => void api('app.reveal', { target }).catch((e: unknown) => toast.error(errorText(e)))

function Detail({ g, measured: m, onCleaned }: { g: Game; measured: GameSizes['sizes'][string] | undefined; onCleaned: () => void }) {
  const { t } = useI18n()
  const q = useApi('library.detail', { id: g.id })
  const launch = async () => {
    try {
      await api('library.launch', { id: g.id })
      toast.info(t('library.opening', { name: g.name }))
    } catch (e) {
      toast.error(errorText(e))
    }
  }
  return (
    <Card eyebrow={STORES[g.store]} title={g.name} action={q.data?.running && <Badge tone="ok">{t('library.running')}</Badge>}>
      <div className="flex flex-wrap gap-2">
        <Button variant="primary" icon={Play} tip={g.launch ? undefined : t('library.noLaunch')} onClick={() => void launch()}>
          {t('library.play')}
        </Button>
        <Button icon={FolderOpen} onClick={() => open(g.path)}>
          {t('library.folder')}
        </Button>
        <Button icon={SlidersHorizontal} onClick={() => go('games.profiles', JSON.stringify({ name: g.name, game: g.id }))}>
          {t('library.newProfile')}
        </Button>
      </div>
      <Stats className="mt-5 grid-cols-2">
        <Stat label={t('library.sizeOnDisk')} value={m ? size(m.bytes) : '—'} hint={!m ? t('library.waiting') : m.workshop > 0 ? t('library.workshop', { size: size(m.workshop) }) : t('common.files', { n: m.files })} />
        <Stat label={t('library.declared')} value={g.declared === null ? '—' : size(g.declared)} />
      </Stats>
      <p className="selectable mt-3 text-[12.5px] break-all text-mute">{g.path}</p>
      <div className="mt-5 border-t border-line-soft pt-5">
        <Resolve q={q} loading={t('library.detailLoading')}>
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
  const { t } = useI18n()
  return (
    <section>
      <h3 className="mb-2 font-medium">{t('library.saves')}</h3>
      {d.saves.length === 0 ? (
        <p className="text-[13px] text-mute">{t('library.noSaves')}</p>
      ) : (
        <ul className="flex flex-col">
          {d.saves.map((s) => (
            <li key={s.path} className="flush-end flex items-center gap-3 border-b border-line-soft py-2.5 last:border-0">
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2">
                  <span className="truncate text-[13px]" data-tip={s.path}>
                    {s.path}
                  </span>
                  {!s.certain && <Badge tip={t('library.likelyTip')}>{t('library.likely')}</Badge>}
                </div>
                <div className="num text-[12.5px] text-mute">
                  {s.source}, {size(s.bytes)}, {t('common.files', { n: s.files })}
                  {s.modified > 0 && t('library.changed', { when: ago(s.modified) })}
                </div>
              </div>
              <IconButton icon={FolderOpen} label={t('library.open', { path: s.path })} onClick={() => open(s.path)} />
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}

function Junk({ g, d, onCleaned }: { g: Game; d: GameDetail; onCleaned: () => void }) {
  const { t } = useI18n()
  const [off, setOff] = useState<Set<string>>(new Set())
  const [busy, setBusy] = useState(false)
  const [freed, setFreed] = useState<string | null>(null)
  const picked = d.junk.filter((j) => !off.has(j.id))
  const total = picked.reduce((t, j) => t + j.bytes, 0)
  const clean = async () => {
    const ok = await ask({
      title: t('library.cleanTitle', { size: size(total) }),
      body: t('library.cleanBody'),
      confirm: t('common.clean'),
    })
    if (!ok) return
    setBusy(true)
    try {
      const r = await api('library.clean', { id: g.id, items: picked.map((j) => j.id) })
      setFreed(t('library.freed', { size: size(r.bytes), n: r.files, kept: r.kept ? ` ${t('library.kept', { n: r.kept })}.` : '' }))
      onCleaned()
    } catch (e) {
      toast.error(errorText(e))
    } finally {
      setBusy(false)
    }
  }
  return (
    <section className="mt-6">
      <h3 className="mb-2 font-medium">{t('library.canClean')}</h3>
      {freed && (
        <div className="mb-3" role="status">
          <Note>{freed}</Note>
        </div>
      )}
      {d.junk.length === 0 ? (
        <p className="text-[13px] text-mute">{t('library.noJunk')}</p>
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
            <span className="text-[13px] text-mute">{d.running ? t('library.closeFirst') : t('library.selected', { n: num(picked.length), total: num(d.junk.length) })}</span>
            <Button icon={Trash2} busy={busy} disabled={!picked.length || d.running} onClick={() => void clean()}>
              {t('library.clean', { size: size(total) })}
            </Button>
          </div>
        </>
      )}
    </section>
  )
}
