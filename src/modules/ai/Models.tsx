import { FolderPlus, FolderSearch, PackageOpen, Plus, RefreshCw, Square, X } from 'lucide-react'
import { useEffect, useState } from 'react'
import { Badge, Button, Card, cn, Empty, Fold, Folds, IconButton, Meter, Page, SearchInput, Select, SortTh, Table, Td, Th, Tr, useGrowing, type Sort } from '@/components/ui'
import { useI18n } from '@/i18n'
import { fail } from '@/lib/fail'
import { ago, byName, facts, fold, num, size } from '@/lib/format'
import { api } from '@/lib/ipc'
import type { Job } from '@/lib/job'
import { intentStore } from '@/lib/nav'
import { createStore, useStore } from '@/lib/store'
import type { AiFile, AiScan, AiSource } from '@/types/ai'
import { Catalog } from './Catalog'
import { Copies } from './Copies'
import { million } from './format'
import { Inspector } from './Inspector'
import { fileName, saveAi, sourceName, useAiSettings, useModels } from './shared'

/** The model in the inspector stays there when the person comes back to this tab. */
const chosen = createStore<string | null>(null)

export default function ModelsPage() {
  const { t } = useI18n()
  const scan = useModels()
  const path = useStore(chosen)
  useEffect(() => {
    // Another screen may ask for a model.
    const asked = intentStore.get()
    if (asked) chosen.set(asked)
    intentStore.set(null)
  }, [])
  const s = scan.data
  return (
    <Page
      title={t('ai.models.title')}
      subtitle={t('ai.models.subtitle')}
      action={
        scan.running ? (
          <Button icon={Square} onClick={() => void scan.stop()}>
            {t('common.stop')}
          </Button>
        ) : (
          <Button icon={RefreshCw} busy={scan.busy} onClick={() => void scan.start()}>
            {t('ai.models.search')}
          </Button>
        )
      }
    >
      <div className={cn('grid gap-5', path && 'xl:grid-cols-2')}>
        <Library scan={scan} path={path} />
        {path && <Inspector path={path} file={s?.items.find((f) => f.path === path)} onPath={chosen.set} refresh={scan.refresh} />}
      </div>
      <Catalog />
      <Folds>
        {s && s.at > 0 && (
          <>
            <Fold id="space" title={t('ai.space.title')} hint={t('ai.space.hint', { size: size(s.sources.reduce((sum, x) => sum + x.bytes, 0)) })}>
              <Space s={s} />
            </Fold>
            <Fold id="copies" title={t('ai.copies.title')} hint={s.groups.length + s.leftovers.length ? t('ai.copies.hint', { n: s.groups.length + s.leftovers.length }) : t('ai.copies.none')}>
              <Copies s={s} refresh={scan.refresh} />
            </Fold>
          </>
        )}
        <Fold id="folders" title={t('ai.models.folders')} hint={t('ai.models.foldersHint')}>
          <Folders scan={scan} />
        </Fold>
      </Folds>
    </Page>
  )
}

type Column = 'name' | 'params' | 'bytes'
/** From this many models on, the list has a scroll of its own. */
const LONG = 11

function Library({ scan, path }: { scan: Job<AiScan>; path: string | null }) {
  const { t } = useI18n()
  const [text, setText] = useState('')
  const [source, setSource] = useState<AiSource | ''>('')
  const [sort, setSort] = useState<Sort<Column>>({ key: 'bytes', desc: true })
  const s = scan.data
  const all = s?.items ?? []
  const wanted = fold(text)
  const list = all
    .filter((f) => (!source || f.source === source) && fold(`${f.name} ${f.repo ?? ''} ${f.tags.join(' ')} ${f.head?.arch ?? ''} ${f.head?.quant ?? ''} ${f.format}`).includes(wanted))
    .sort((a, b) => (sort.desc ? -1 : 1) * (sort.key === 'name' ? byName(a.name, b.name) : sort.key === 'params' ? (a.head?.params ?? 0) - (b.head?.params ?? 0) : a.bytes - b.bytes))
  const [most, end] = useGrowing(list.length)
  const other = async () => {
    try {
      const file = await api('ai.chooseFile')
      if (file) chosen.set(file)
    } catch (e) {
      fail(e)
    }
  }
  return (
    <Card
      title={t('ai.models.list')}
      subtitle={
        scan.running
          ? t('ai.models.looking', { folder: s?.folder || '…' })
          : s?.at
            ? t('ai.models.found', { n: all.length, size: size(all.reduce((sum, f) => sum + f.disk, 0)), when: ago(s.at) })
            : t('ai.models.never')
      }
      action={
        <Button size="sm" icon={FolderSearch} onClick={() => void other()} tip={t('ai.models.otherTip')}>
          {t('ai.models.other')}
        </Button>
      }
    >
      <div className="mb-3 flex gap-2">
        <SearchInput className="min-w-0 flex-1" placeholder={t('ai.models.filter')} value={text} onChange={setText} />
        <Select
          label={t('ai.models.source')}
          value={source}
          onChange={setSource}
          options={[{ value: '' as AiSource | '', label: t('ai.models.everySource') }, ...(s?.sources ?? []).map((x) => ({ value: x.source as AiSource | '', label: sourceName(t, x.source) }))]}
        />
      </div>
      {list.length === 0 ? (
        <Empty icon={PackageOpen} title={scan.running ? t('ai.common.searching') : all.length ? t('ai.models.noMatch') : t('ai.models.none')}>
          {!scan.running && !all.length && t('ai.models.noneHint')}
        </Empty>
      ) : (
        // Beside the details of a model, a long list goes down to where they end.
        <Table className={cn('max-h-[452px]', path && list.length >= LONG && 'xl:max-h-none xl:min-h-0 xl:flex-[1_1_452px]')} end={end}>
          <thead>
            <tr>
              <SortTh k="name" sort={sort} onSort={setSort}>
                {t('ai.matrix.model')}
              </SortTh>
              {!path && <Th>{t('ai.models.source')}</Th>}
              <Th>{t('ai.quants.format')}</Th>
              <SortTh k="params" sort={sort} onSort={setSort} right>
                {t('ai.models.params')}
              </SortTh>
              <SortTh k="bytes" sort={sort} onSort={setSort} right>
                {t('ai.matrix.size')}
              </SortTh>
            </tr>
          </thead>
          <tbody>
            {list.slice(0, most).map((f) => (
              <Tr key={f.path} selected={f.path === path} onClick={() => chosen.set(f.path)} className="cursor-pointer">
                <Td className="max-w-0 w-full">
                  <button type="button" className="block w-full truncate text-left" onClick={() => chosen.set(f.path)} data-tip={facts([f.repo, f.path])}>
                    {f.name}
                  </button>
                </Td>
                {!path && <Td className="whitespace-nowrap text-mute">{sourceName(t, f.source)}</Td>}
                <Td className="whitespace-nowrap">
                  <Status f={f} />
                </Td>
                <Td right className="text-mute">
                  {f.head?.params ? million(f.head.params) : '—'}
                </Td>
                <Td right>{size(f.bytes)}</Td>
              </Tr>
            ))}
          </tbody>
        </Table>
      )}
    </Card>
  )
}

function Status({ f }: { f: AiFile }) {
  const { t } = useI18n()
  if (f.cloud) return <Badge tip={t('ai.models.cloudTip')}>{t('ai.models.cloud')}</Badge>
  if (f.problem)
    return (
      <Badge tone="crit" tip={f.problem}>
        {t('ai.models.broken')}
      </Badge>
    )
  if (f.missing)
    return (
      <Badge tone="warn" tip={t('ai.models.missingTip')}>
        {t('ai.models.missing', { n: f.missing })}
      </Badge>
    )
  return <span className="text-mute">{f.head?.quant ?? (f.format === 'gguf' ? 'GGUF' : f.format)}</span>
}

/** Folders that the person added to the ones alkaline already knows. */
function Folders({ scan }: { scan: Job<AiScan> }) {
  const { t } = useI18n()
  const settings = useAiSettings()
  if (!settings) return null
  const save = async (folders: string[]) => {
    await saveAi({ folders })
    await scan.start()
  }
  const add = async () => {
    try {
      const f = await api('app.pickFolder')
      if (f && !settings.folders.includes(f)) await save([...settings.folders, f])
    } catch (e) {
      fail(e)
    }
  }
  return (
    <div>
      <p className="text-[13px] text-mute">{t('ai.models.places')}</p>
      <div className="mt-3 flex flex-wrap items-center gap-2">
        {settings.folders.map((f) => (
          <span key={f} className="inline-flex h-7 max-w-full items-center gap-1 rounded-lg border border-line bg-pill-hover pr-0.5 pl-2.5 text-[12.5px]">
            <span className="truncate" data-tip={f}>
              {f}
            </span>
            <IconButton icon={X} size="xs" label={t('ai.models.removeFolder', { name: fileName(f) || f })} disabled={scan.running} onClick={() => void save(settings.folders.filter((x) => x !== f))} />
          </span>
        ))}
        <Button size="sm" icon={settings.folders.length ? Plus : FolderPlus} disabled={scan.running} onClick={() => void add()}>
          {t('ai.models.addFolder')}
        </Button>
      </div>
    </div>
  )
}

/** How much of each drive the models take, and which program they belong to. */
function Space({ s }: { s: AiScan }) {
  const { t } = useI18n()
  const total = s.sources.reduce((sum, x) => sum + x.bytes, 0)
  const parts = [
    { id: 'models', color: 'series-1', label: t('ai.space.models') },
    { id: 'rest', color: 'series-3', label: t('ai.space.rest') },
    { id: 'free', color: 'track', label: t('ai.space.free') },
  ]
  return (
    <Card title={t('ai.space.title')} info={t('ai.space.about')}>
      {total === 0 ? (
        <p className="text-[13px] text-mute">{t('ai.models.none')}</p>
      ) : (
        <>
          <ul className="flex flex-col gap-4">
            {s.drives.map((d) => {
              const values = [d.models, Math.max(0, d.used - d.models), d.total - d.used]
              return (
                <li key={d.letter}>
                  <div className="mb-1.5 flex items-baseline justify-between gap-4 text-[13px]">
                    <span className="font-medium">{d.letter}</span>
                    <span className="num text-mute">{t('ai.space.of', { size: size(d.models), total: size(d.total), pct: num((d.models / d.total) * 100, d.models / d.total < 0.1 ? 1 : 0) })}</span>
                  </div>
                  <div className="flex h-3 overflow-hidden rounded-full border border-line-soft bg-track">
                    {parts.map((p, i) => (
                      <span key={p.id} className={cn('h-full', i < 2 && 'border-r border-canvas')} style={{ width: `${(values[i]! / d.total) * 100}%`, background: `var(--${p.color})` }} data-tip={`${p.label}: ${size(values[i]!)}`} />
                    ))}
                  </div>
                </li>
              )
            })}
          </ul>
          <div className="mt-3 flex flex-wrap gap-x-5 gap-y-1 text-[12.5px] text-mute">
            {parts.map((p) => (
              <span key={p.id} className="inline-flex items-center gap-2">
                <span className="size-2.5 rounded-[3px] border border-line-soft" style={{ background: `var(--${p.color})` }} aria-hidden />
                {p.label}
              </span>
            ))}
          </div>
          <ul className="mt-5 flex flex-col gap-2.5">
            {s.sources.map((x) => (
              <li key={x.source} className="grid grid-cols-[minmax(0,1fr)_minmax(0,1.2fr)_76px] items-center gap-4 text-[13px]">
                <span className="truncate">
                  {sourceName(t, x.source)} <span className="text-mute">{t('ai.space.count', { n: x.count })}</span>
                </span>
                <Meter value={x.bytes} max={total} label={sourceName(t, x.source)} className="h-1.5" />
                <span className="num text-right">{size(x.bytes)}</span>
              </li>
            ))}
          </ul>
        </>
      )}
    </Card>
  )
}
