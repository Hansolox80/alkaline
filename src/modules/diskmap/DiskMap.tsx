import { ChevronRight, File, Folder, FolderOpen, FolderSearch, HardDrive, RefreshCw, Square } from 'lucide-react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Button, Card, cn, Empty, ErrorNote, Loading, Meter, Note, Page, Resolve, toneFor } from '@/components/ui'
import { fail } from '@/lib/fail'
import { date, num, pct, plural, size, timer } from '@/lib/format'
import { api, errorText, useApi } from '@/lib/ipc'
import { go } from '@/lib/nav'
import type { DiskBlock, DiskInner, DiskMapStatus, DiskView, Volume } from '@/types/ipc'
import { squarify, type Rect } from './treemap'

const reveal = (target: string) => void api('app.reveal', { target }).catch(fail)

export default function DiskMapPage() {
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
      title="Mapa de disco"
      subtitle="Cada bloco é uma pasta, com área proporcional ao espaço que ela ocupa"
      action={
        <div className="flex gap-2">
          {s?.done && !running && (
            <Button icon={RefreshCw} onClick={() => void start(s.root)}>
              Analisar de novo
            </Button>
          )}
          <Button icon={FolderSearch} disabled={running} onClick={() => void pick()}>
            Escolher pasta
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

function Volumes({ current, onPick }: { current: string | null; onPick: (root: string) => void }) {
  const q = useApi('diskmap.volumes')
  return (
    <Resolve q={q} loading="Lendo as unidades">
      {(list) => (
        <div className={cn('grid gap-4', list.length > 2 ? 'md:grid-cols-3' : 'md:grid-cols-2')}>
          {list.map((v) => (
            <VolumeCard key={v.letter} v={v} active={current?.toLowerCase() === `${v.letter}\\`.toLowerCase()} onPick={() => onPick(`${v.letter}\\`)} />
          ))}
        </div>
      )}
    </Resolve>
  )
}

function VolumeCard({ v, active, onPick }: { v: Volume; active: boolean; onPick: () => void }) {
  const used = ((v.total - v.free) / v.total) * 100
  return (
    <button type="button" onClick={onPick} className={cn('card-surface p-5 text-left transition-colors hover:border-line-strong', active && 'border-line-strong')}>
      <div className="flex items-center gap-2.5">
        <HardDrive size={17} strokeWidth={1.7} className="text-mute" aria-hidden />
        <span className="font-medium">
          {v.label || 'Disco local'} ({v.letter})
        </span>
        <span className="ml-auto text-[13px] text-mute">{active ? 'Analisado' : 'Analisar'}</span>
      </div>
      <div className="num mt-3 mb-2 flex justify-between text-[13px]">
        <span>{size(v.free)} livres</span>
        <span className="text-mute">de {size(v.total)}</span>
      </div>
      <Meter value={used} tone={toneFor(used, 85, 95)} label={`${v.letter} ${pct(used)} ocupado`} />
    </button>
  )
}

function Scanning({ s, onStop }: { s: DiskMapStatus; onStop: () => void }) {
  return (
    <Card title={`Analisando ${s.root}`} action={<Button icon={Square} onClick={onStop}>Parar</Button>}>
      <div className="num mb-2 flex justify-between text-[13.5px]">
        <span>
          {size(s.bytes)} em {plural(s.files, 'arquivo', 'arquivos')}
        </span>
        <span className="text-mute">{timer(s.seconds)}</span>
      </div>
      {s.used ? <Meter value={s.bytes} max={s.used} label="Progresso da análise" /> : <p className="text-[13px] text-mute">O tamanho total só é conhecido no fim.</p>}
    </Card>
  )
}

function Map({ s }: { s: DiskMapStatus }) {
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
  // Alt + seta ou Backspace sobem um nível, como no Explorer.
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
  if (error) return <Card><Empty title="O mapa saiu da memória">{errorText(error)}</Empty></Card>
  if (!view) return <Card><Loading /></Card>
  return (
    <>
      <Card>
        <div className="mb-4 flex items-center gap-3">
          <nav aria-label="Caminho" className="flex min-w-0 flex-1 flex-wrap items-center gap-0.5 text-[14px]">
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
            {size(view.size)}, {plural(view.files, 'arquivo', 'arquivos')}
          </span>
          <Button size="sm" icon={FolderOpen} onClick={() => reveal(view.path)}>
            Abrir no Explorer
          </Button>
        </div>
        {view.blocks.length ? <Treemap key={view.id} v={view} onOpen={(id) => void open(id)} /> : <Empty icon={Folder} title="Pasta vazia" />}
      </Card>
      <div className="grid items-start gap-5 xl:grid-cols-2">
        <Folders v={view} onOpen={(id) => void open(id)} />
        <BigFiles v={view} />
      </div>
      <p className="num text-[13px] text-mute">
        Análise de {s.root} em {timer(s.seconds)}. O tamanho é o espaço ocupado no disco, que pode ser menor que o do arquivo quando o Windows o compacta.
        {s.denied > 0 && ` ${plural(s.denied, 'pasta protegida não pôde ser lida', 'pastas protegidas não puderam ser lidas')}${s.root.endsWith(':\\') ? '; no modo completo aparecem mais' : ''}.`}
        {s.used && hidden > s.used / 100 && ` Faltam ${size(hidden)} para o total usado: pastas protegidas, pontos de restauração e o controle interno do disco.`} Para liberar espaço com segurança, use o{' '}
        <button type="button" className="text-ink underline decoration-line-strong underline-offset-2" onClick={() => go('tools.cleaner')}>
          Limpador
        </button>
        .
      </p>
    </>
  )
}

/** Espaço entre blocos e altura da faixa com o nome, em px. */
const GAP = 2
const HEAD = 24

function Treemap({ v, onOpen }: { v: DiskView; onOpen: (id: number) => void }) {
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
    <div ref={box} role="group" aria-label={`Pastas de ${v.path}`} className="relative h-[clamp(320px,56vh,620px)] overflow-hidden rounded-lg">
      {dim.w > 0 && v.blocks.map((b, i) => <BlockView key={`${b.kind}${b.id ?? ''}`} b={b} r={rects[i]!} total={v.size} onOpen={onOpen} />)}
    </div>
  )
}

const place = (r: Rect) => ({ left: r.x, top: r.y, width: Math.max(0, r.w - GAP), height: Math.max(0, r.h - GAP) })

function BlockView({ b, r, total, onOpen }: { b: DiskBlock; r: Rect; total: number; onOpen: (id: number) => void }) {
  if (r.w < 3 || r.h < 3) return null
  const named = r.w > 52 && r.h > 22
  const nested = b.inner.length > 0 && r.w > 90 && r.h > 80
  const share = pct((b.size / total) * 100, 1)
  const tip = `${b.name}\n${size(b.size)} (${share}), ${plural(b.files, 'arquivo', 'arquivos')}`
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
          {r.w > 130 && <span className="num shrink-0 text-mute">{size(b.size)}</span>}
        </div>
      )}
      {nested && <Inside list={b.inner} path={b.name} box={{ x: 4, y: HEAD, w: r.w - GAP - 10, h: r.h - GAP - HEAD - 6 }} onOpen={onOpen} />}
    </div>
  )
}

/** Os níveis de dentro de um bloco. Cada um só aparece se couber de forma legível. */
function Inside({ list, path, box, onOpen }: { list: DiskInner[]; path: string; box: Rect; onOpen: (id: number) => void }) {
  const rects = squarify(list.map((x) => x.size), { ...box, x: 0, y: 0 })
  return (
    <div className="absolute" style={{ left: box.x, top: box.y, width: box.w, height: box.h }}>
      {list.map((x, i) => {
        const q = rects[i]!
        if (q.w < 4 || q.h < 4) return null
        const { id } = x
        const full = `${path}\\${x.name}`
        const named = q.w > 46 && q.h > 19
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
                <span className={cn('min-w-0 flex-1 truncate', id === null && 'text-mute')}>{x.name || 'Outros'}</span>
                {q.w > 124 && <span className="num shrink-0 text-mute">{size(x.size)}</span>}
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
  const list = v.blocks.slice(0, 12)
  return (
    <Card title="Maiores pastas aqui">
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
  return (
    <Card title="Maiores arquivos aqui dentro">
      {v.big.length === 0 ? (
        <p className="text-[13.5px] text-mute">Nenhum arquivo de 64 MB ou mais nesta pasta.</p>
      ) : (
        <ul>
          {v.big.slice(0, 12).map((f) => (
            <li key={f.path} className="flex items-center gap-3 border-b border-line-soft py-1.5 last:border-0">
              <div className="min-w-0 flex-1">
                <div className="truncate">{f.path.slice(f.path.lastIndexOf('\\') + 1)}</div>
                <div className="truncate text-[12.5px] text-mute" data-tip={f.path}>
                  {f.path.slice(v.path.length).replace(/^\\/, '').replace(/\\?[^\\]*$/, '') || 'nesta pasta'}, {date(f.modified)}
                </div>
              </div>
              <span className="num shrink-0">{size(f.size)}</span>
              <Button size="sm" variant="ghost" icon={FolderOpen} tip="Mostrar no Explorer" aria-label={`Mostrar ${f.path} no Explorer`} onClick={() => reveal(f.path)} />
            </li>
          ))}
        </ul>
      )}
      {v.big.length > 12 && <p className="num mt-3 text-[13px] text-mute">Mais {num(v.big.length - 12)} acima de 64 MB.</p>}
    </Card>
  )
}
