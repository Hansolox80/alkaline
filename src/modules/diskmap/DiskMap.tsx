import { ChevronRight, File, Folder, FolderOpen, FolderSearch, HardDrive, RefreshCw, Square } from 'lucide-react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Button, Card, cn, Empty, ErrorNote, IconButton, Loading, Meter, Note, Page, Resolve, toneFor } from '@/components/ui'
import { rich, useI18n } from '@/i18n'
import { fail } from '@/lib/fail'
import { date, num, pct, size, timer } from '@/lib/format'
import { api, errorText, useApi } from '@/lib/ipc'
import { go } from '@/lib/nav'
import type { DiskBlock, DiskInner, DiskMapStatus, DiskView, Volume } from '@/types/ipc'
import { fitsBeside, readable, squarify, type Rect } from './treemap'

const reveal = (target: string) => void api('app.reveal', { target }).catch(fail)

export default function DiskMapPage() {
  const { t } = useI18n()
  const [active, setActive] = useState(false)
  const q = useApi('diskmap.status', undefined, { every: active ? 250 : 20_000 })
  const s = q.data
  const running = s?.running ?? false
  if (running !== active) setActive(running)
  const { refresh } = q
  const start = async (root: string) => {
    await api('diskmap.start', { root }).catch(fail)
    await refresh()
  }
  const pick = async () => {
    try {
      const dir = await api('app.pickFolder')
      if (dir) await start(dir)
    } catch (e) {
      fail(e)
    }
  }
  return (
    <Page
      title={t('nav.tools.diskmap.title')}
      subtitle={t('diskmap.subtitle')}
      action={
        <div className="flex gap-2">
          {s?.done && !running && (
            <Button icon={RefreshCw} onClick={() => void start(s.root)}>
              {t('diskmap.again')}
            </Button>
          )}
          <Button icon={FolderSearch} disabled={running} onClick={() => void pick()}>
            {t('diskmap.pick')}
          </Button>
        </div>
      }
    >
      {!s ? (
        <Card>{q.error ? <ErrorNote error={q.error} onRetry={() => void refresh()} /> : <Loading />}</Card>
      ) : running ? (
        <Scanning s={s} onStop={() => void api('diskmap.stop').then(refresh, fail)} />
      ) : (
        <>
          {s.error && <Note tone="warn">{s.error}</Note>}
          <Volumes current={s.done ? s.root : null} onPick={(r) => void start(r)} />
          {s.done && <Map key={`${s.root}|${s.seconds}`} s={s} />}
        </>
      )}
    </Page>
  )
}

/** As many columns as leave no card alone in the last row. */
const COLUMNS: Record<number, string> = { 1: '', 2: 'grid-cols-2', 3: 'grid-cols-3', 4: 'grid-cols-2 xl:grid-cols-4' }

function Volumes({ current, onPick }: { current: string | null; onPick: (root: string) => void }) {
  const { t } = useI18n()
  const q = useApi('diskmap.volumes')
  return (
    <Resolve q={q} loading={t('diskmap.loading')}>
      {(list) => (
        <div className={cn('grid gap-5', COLUMNS[list.length] ?? 'grid-cols-3')}>
          {list.map((v) => (
            <VolumeCard key={v.letter} v={v} active={current?.toLowerCase() === `${v.letter}\\`.toLowerCase()} onPick={() => onPick(`${v.letter}\\`)} />
          ))}
        </div>
      )}
    </Resolve>
  )
}

function VolumeCard({ v, active, onPick }: { v: Volume; active: boolean; onPick: () => void }) {
  const { t } = useI18n()
  const used = ((v.total - v.free) / v.total) * 100
  const name = `${v.label || t('diskmap.localDisk')} (${v.letter})`
  return (
    <button type="button" onClick={onPick} className={cn('card-surface p-5 text-left transition-colors hover:border-line-strong', active && 'border-line-strong')}>
      <div className="flex items-center gap-2.5">
        <HardDrive size={17} strokeWidth={1.7} className="shrink-0 text-mute" aria-hidden />
        <span className="truncate font-medium" data-tip={name}>
          {name}
        </span>
        <span className="ml-auto shrink-0 text-[13px] text-mute">{active ? t('diskmap.analyzed') : t('diskmap.analyze')}</span>
      </div>
      <div className="num mt-3 mb-2 flex justify-between text-[13px]">
        <span>{t('diskmap.free', { size: size(v.free) })}</span>
        <span className="text-mute">{t('diskmap.of', { size: size(v.total) })}</span>
      </div>
      <Meter value={used} tone={toneFor(used, 85, 95)} label={t('diskmap.used', { drive: v.letter, n: pct(used) })} />
    </button>
  )
}

function Scanning({ s, onStop }: { s: DiskMapStatus; onStop: () => void }) {
  const { t } = useI18n()
  return (
    <Card title={t('diskmap.analyzing', { root: s.root })} action={<Button icon={Square} onClick={onStop}>{t('common.stop')}</Button>}>
      <div className="num mb-2 flex justify-between text-[13.5px]">
        <span>
          {t('diskmap.progressLine', { size: size(s.bytes), n: s.files })}
        </span>
        <span className="text-mute">{timer(s.seconds)}</span>
      </div>
      {s.used ? <Meter value={s.bytes} max={s.used} label={t('diskmap.progress')} /> : <p className="text-[13px] text-mute">{t('diskmap.unknownTotal')}</p>}
    </Card>
  )
}

function Map({ s }: { s: DiskMapStatus }) {
  const { t } = useI18n()
  const [view, setView] = useState<DiskView | null>(null)
  const [error, setError] = useState<unknown>(null)
  const open = useCallback(async (dir: number) => {
    try {
      setView(await api('diskmap.view', { dir }))
      setError(null)
    } catch (e) {
      setError(e)
    }
  }, [])
  useEffect(() => void open(0), [open])
  const up = view && view.crumbs.length > 1 ? view.crumbs[view.crumbs.length - 2]!.id : null
  // Alt + arrow or Backspace goes up one level, like in Explorer.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const typing = e.target instanceof HTMLInputElement
      if (up !== null && !typing && (e.key === 'Backspace' || (e.altKey && e.key === 'ArrowUp'))) {
        e.preventDefault()
        void open(up)
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [up, open])
  const hidden = s.used ? s.used - s.bytes : 0
  if (error) return <Card><Empty title={t('diskmap.gone')}>{errorText(error)}</Empty></Card>
  if (!view) return <Card><Loading /></Card>
  return (
    <>
      <Card>
        <div className="mb-4 flex items-center gap-3">
          <nav aria-label={t('diskmap.path')} className="flex min-w-0 flex-1 flex-wrap items-center gap-0.5 text-[14px]">
            {view.crumbs.map((c, i) => (
              <span key={c.id} className="flex min-w-0 items-center gap-0.5">
                {i > 0 && <ChevronRight size={14} className="shrink-0 text-faint" aria-hidden />}
                {i === view.crumbs.length - 1 ? (
                  <span className="truncate px-1.5 font-medium">{c.name}</span>
                ) : (
                  <button type="button" onClick={() => void open(c.id)} className="truncate rounded-md px-1.5 py-0.5 text-mute hover:bg-pill-hover hover:text-ink">
                    {c.name}
                  </button>
                )}
              </span>
            ))}
          </nav>
          <span className="num shrink-0 text-[13px] text-mute">
            {size(view.size)}, {t('common.files', { n: view.files })}
          </span>
          <Button size="sm" icon={FolderOpen} onClick={() => reveal(view.path)}>
            {t('diskmap.openExplorer')}
          </Button>
        </div>
        {view.blocks.length ? <Treemap key={view.id} v={view} onOpen={(id) => void open(id)} /> : <Empty icon={Folder} title={t('diskmap.emptyFolder')} />}
      </Card>
      <div className="grid gap-5 xl:grid-cols-2">
        <Folders v={view} onOpen={(id) => void open(id)} />
        <BigFiles v={view} />
      </div>
      <p className="num text-[13px] text-mute">
        {t('diskmap.summary', { root: s.root, time: timer(s.seconds) })}
        {s.denied > 0 && t('diskmap.denied', { n: s.denied, more: s.root.endsWith(':\\') ? t('diskmap.moreInFull') : '' })}
        {s.used && hidden > s.used / 100 && t('diskmap.hidden', { size: size(hidden) })}{' '}
        {rich('diskmap.useCleaner', {
          cleaner: (
            <button type="button" className="text-ink underline decoration-line-strong underline-offset-2" onClick={() => go('tools.cleaner')}>
              {t('nav.tools.cleaner.title')}
            </button>
          ),
        })}
      </p>
    </>
  )
}

/** Space between blocks and height of the strip with the name, in px. */
const GAP = 2
const HEAD = 24

function Treemap({ v, onOpen }: { v: DiskView; onOpen: (id: number) => void }) {
  const { t } = useI18n()
  const box = useRef<HTMLDivElement>(null)
  const [dim, setDim] = useState({ w: 0, h: 0 })
  useEffect(() => {
    const el = box.current
    if (!el) return
    const o = new ResizeObserver(([e]) => e && setDim({ w: Math.floor(e.contentRect.width), h: Math.floor(e.contentRect.height) }))
    o.observe(el)
    return () => o.disconnect()
  }, [])
  const rects = useMemo(() => squarify(v.blocks.map((b) => b.size), { x: 0, y: 0, ...dim }), [v, dim])
  return (
    <div ref={box} role="group" aria-label={t('diskmap.foldersOf', { path: v.path })} className="relative h-[clamp(320px,56vh,620px)] overflow-hidden rounded-lg">
      {dim.w > 0 && v.blocks.map((b, i) => <BlockView key={`${b.kind}${b.id ?? ''}`} b={b} r={rects[i]!} total={v.size} onOpen={onOpen} />)}
    </div>
  )
}

const place = (r: Rect) => ({ left: r.x, top: r.y, width: Math.max(0, r.w - GAP), height: Math.max(0, r.h - GAP) })

function BlockView({ b, r, total, onOpen }: { b: DiskBlock; r: Rect; total: number; onOpen: (id: number) => void }) {
  const { t } = useI18n()
  if (r.w < 3 || r.h < 3) return null
  const named = r.h > 22 && readable(b.name, r.w, 12.5)
  const nested = b.inner.length > 0 && r.w > 90 && r.h > 80
  const share = pct((b.size / total) * 100, 1)
  const tip = `${b.name}\n${size(b.size)} (${share}), ${t('common.files', { n: b.files })}`
  const { id } = b
  return (
    <div
      role={id === null ? undefined : 'button'}
      tabIndex={id === null ? undefined : 0}
      aria-label={tip.replace('\n', ', ')}
      data-tip={tip}
      onClick={() => id !== null && onOpen(id)}
      onKeyDown={(e) => {
        if (id !== null && (e.key === 'Enter' || e.key === ' ')) {
          e.preventDefault()
          onOpen(id)
        }
      }}
      style={place(r)}
      className={cn('group absolute overflow-hidden rounded-[5px] border text-left', id === null ? 'border-line-soft bg-track text-mute' : 'cursor-pointer border-line bg-tile hover:border-line-strong hover:bg-tile-hover')}
    >
      {named && (
        <div className="flex h-6 items-center gap-2 px-1.5 text-[12.5px] leading-6">
          <span className="min-w-0 flex-1 truncate font-medium">{b.name}</span>
          {fitsBeside(b.name, r.w, 12.5) && <span className="num shrink-0 text-mute">{size(b.size)}</span>}
        </div>
      )}
      {nested && <Inside list={b.inner} path={b.name} box={{ x: 4, y: HEAD, w: r.w - GAP - 10, h: r.h - GAP - HEAD - 6 }} onOpen={onOpen} />}
    </div>
  )
}

/** The levels inside a block. Each one only shows up if it fits in a readable way. */
function Inside({ list, path, box, onOpen }: { list: DiskInner[]; path: string; box: Rect; onOpen: (id: number) => void }) {
  const rects = squarify(list.map((x) => x.size), { ...box, x: 0, y: 0 })
  return (
    <div className="absolute" style={{ left: box.x, top: box.y, width: box.w, height: box.h }}>
      {list.map((x, i) => {
        const q = rects[i]!
        if (q.w < 4 || q.h < 4) return null
        const { id } = x
        const full = `${path}\\${x.name}`
        const named = q.h > 19 && readable(x.name, q.w, 11.5)
        const deep = x.inner && q.w > 110 && q.h > 74
        return (
          <div
            key={id ?? 'rest'}
            data-tip={id === null ? undefined : `${full}\n${size(x.size)}`}
            onClick={(e) => {
              if (id === null) return
              e.stopPropagation()
              onOpen(id)
            }}
            style={place(q)}
            className={cn('absolute overflow-hidden rounded-[3px] border border-line-soft', id === null ? 'bg-track/40' : 'bg-tile-in hover:bg-tile-hot')}
          >
            {named && (
              <div className="flex items-baseline gap-2 px-1.5 text-[11.5px] leading-5">
                <span className={cn('min-w-0 flex-1 truncate', id === null && 'text-mute')}>{x.name}</span>
                {fitsBeside(x.name, q.w, 11.5) && <span className={cn('num shrink-0', id === null ? 'text-mute' : 'text-fill-2')}>{size(x.size)}</span>}
              </div>
            )}
            {deep && <Inside list={x.inner!} path={full} box={{ x: 3, y: 20, w: q.w - GAP - 6, h: q.h - GAP - 23 }} onOpen={onOpen} />}
          </div>
        )
      })}
    </div>
  )
}

function Folders({ v, onOpen }: { v: DiskView; onOpen: (id: number) => void }) {
  const { t } = useI18n()
  const list = v.blocks.slice(0, 12)
  return (
    <Card title={t('diskmap.biggestFolders')}>
      <ul>
        {list.map((b) => (
          <li key={`${b.kind}${b.id ?? ''}`} className="border-b border-line-soft last:border-0">
            <button type="button" disabled={b.id === null} onClick={() => b.id !== null && onOpen(b.id)} className="flex w-full items-center gap-3 py-2 text-left enabled:hover:text-ink">
              {b.kind === 'files' ? <File size={15} className="shrink-0 text-mute" aria-hidden /> : <Folder size={15} className="shrink-0 text-mute" aria-hidden />}
              <span className="min-w-0 flex-1 truncate">{b.name}</span>
              <span className="w-24 shrink-0">
                <Meter value={b.size} max={v.size} label={`${b.name}: ${pct((b.size / v.size) * 100, 1)}`} />
              </span>
              <span className="num w-20 shrink-0 text-right">{size(b.size)}</span>
              <span className="num w-12 shrink-0 text-right text-mute">{pct((b.size / v.size) * 100, 1)}</span>
            </button>
          </li>
        ))}
      </ul>
    </Card>
  )
}

function BigFiles({ v }: { v: DiskView }) {
  const { t } = useI18n()
  return (
    <Card title={t('diskmap.biggestFiles')}>
      {v.big.length === 0 ? (
        <p className="text-[13.5px] text-mute">{t('diskmap.noBig')}</p>
      ) : (
        <ul>
          {v.big.slice(0, 12).map((f) => (
            <li key={f.path} className="flush-end flex items-center gap-3 border-b border-line-soft py-1.5 last:border-0">
              <div className="min-w-0 flex-1">
                <div className="truncate">{f.path.slice(f.path.lastIndexOf('\\') + 1)}</div>
                <div className="truncate text-[12.5px] text-mute" data-tip={f.path}>
                  {f.path.slice(v.path.length).replace(/^\\/, '').replace(/\\?[^\\]*$/, '') || t('diskmap.thisFolder')}, {date(f.modified)}
                </div>
              </div>
              <span className="num shrink-0">{size(f.size)}</span>
              <IconButton icon={FolderOpen} label={t('diskmap.showIn', { path: f.path })} data-tip={t('diskmap.showExplorer')} onClick={() => reveal(f.path)} />
            </li>
          ))}
        </ul>
      )}
      {v.big.length > 12 && <p className="num mt-3 text-[13px] text-mute">{t('diskmap.moreBig', { n: num(v.big.length - 12) })}</p>}
    </Card>
  )
}
