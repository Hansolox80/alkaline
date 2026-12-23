import { Play, Square, Trash2 } from 'lucide-react'
import { useEffect, useState, type ReactNode } from 'react'
import { ask, Button, Card, cn, DeltaText, IconButton, Note, Page, Segmented, Select, Table, Td, Th, Tr } from '@/components/ui'
import { delta, previous } from '@/lib/compare'
import { ago, dateTime, mem } from '@/lib/format'
import { api, errorText, useApi } from '@/lib/ipc'
import { useJob } from '@/lib/job'
import { persisted, useStore } from '@/lib/store'
import { toast } from '@/lib/toast'
import type { BenchEntry, BenchId, BenchJob, BenchQuality, BenchSetup, BenchStatus } from '@/types/ipc'
import { BENCHES, BENCH_IDS, headline, metric, metricText, SHORT } from './meta'
import { AiTable, DiskGrid, FrameView, MemoryView, MetricList, Progress } from './views'

const prefs = persisted('bench', {
  tab: 'render' as BenchId,
  mode: 'both' as 'multi' | 'single' | 'both',
  seconds: 15,
  height: 1080,
  quality: 'high' as BenchQuality,
  sceneSeconds: 30,
  grains: 500_000,
  drive: '',
  sizeMb: 1024,
})
type Prefs = ReturnType<typeof prefs.get>
const set = (p: Partial<Prefs>) => prefs.set((s) => ({ ...s, ...p }))

const WIDTHS: Record<number, number> = { 720: 1280, 1080: 1920, 1440: 2560, 2160: 3840 }

function jobOf(p: Prefs, drive: string): BenchJob {
  switch (p.tab) {
    case 'render':
      return { id: 'render', mode: p.mode, seconds: p.seconds }
    case 'scene':
      return { id: 'scene', width: WIDTHS[p.height]!, height: p.height, quality: p.quality, seconds: p.sceneSeconds }
    case 'physics':
      return { id: 'physics', grains: p.grains }
    case 'memory':
      return { id: 'memory', drive }
    case 'disk':
      return { id: 'disk', drive, sizeMb: p.sizeMb }
    case 'ai':
      return { id: 'ai' }
  }
}

export default function BenchmarksPage() {
  const job = useJob('bench.status', 'bench.start', 'bench.stop', 330)
  const results = useApi('bench.results')
  const setup = useApi('bench.setup')
  const p = useStore(prefs)
  const [picked, setPicked] = useState<number | null>(null)
  const s = job.data
  const current = job.running ? (s?.id ?? null) : null

  // Mostra o teste em andamento ao abrir a tela e busca o histórico quando um termina.
  useEffect(() => {
    if (current) set({ tab: current })
  }, [current])
  const done = s?.result?.ts
  const { refresh } = results
  useEffect(() => {
    if (done) void refresh()
  }, [done, refresh])

  const all = results.data ?? []
  const list = all.filter((e) => e.id === p.tab)
  const entry = list.find((e) => e.ts === picked) ?? list.at(-1) ?? null
  const live = current === p.tab && s ? s : null
  const drives = setup.data?.drives ?? []
  const drive = (drives.find((d) => d.letter === p.drive) ?? drives.find((d) => d.system) ?? drives[0])?.letter ?? ''

  const start = async () => {
    setPicked(null)
    const args = jobOf(p, drive)
    if ((await job.start(args)) && args.id === 'scene' && import.meta.env.DEV && !window.__TAURI_INTERNALS__) {
      window.open(`/?lab=${encodeURIComponent(JSON.stringify({ view: 'bench', device: null, options: args }))}`)
    }
  }
  const remove = async (e: BenchEntry) => {
    const ok = await ask({ title: 'Apagar este resultado?', body: `${BENCHES[e.id].title}, ${dateTime(e.ts)}. Ele deixa de aparecer nas comparações.`, confirm: 'Apagar', danger: true })
    if (!ok) return
    await api('bench.deleteResult', { ts: e.ts }).catch((err: unknown) => toast.error(errorText(err)))
    await refresh()
  }

  return (
    <Page title="Benchmarks" subtitle="Seis testes com histórico neste PC, para comparar antes e depois de cada mudança">
      <div role="tablist" aria-label="Testes" className="grid grid-cols-3 gap-3 xl:grid-cols-6">
        {BENCH_IDS.map((id) => (
          <Tile key={id} id={id} last={all.findLast((e) => e.id === id)} selected={p.tab === id} running={current === id} onSelect={() => (setPicked(null), set({ tab: id }))} />
        ))}
      </div>
      <Card>
        <div className="grid gap-7 lg:grid-cols-[minmax(0,1fr)_300px]">
          <div className="flex min-w-0 flex-col gap-4">
            <View id={p.tab} entry={entry} before={entry && previous(list, entry)} live={live} frame={s?.id === p.tab ? s.frame : 0} />
            {live && <Progress s={live} />}
            {!job.running && s?.id === p.tab && s.error && <Note tone="crit">{s.error}</Note>}
            {!job.running && s?.id === p.tab && s.stopped && <Note>Teste interrompido. Nada foi salvo.</Note>}
          </div>
          <div className="flex flex-col gap-5">
            <p className="text-[13px] leading-5 text-mute">{BENCHES[p.tab].about}</p>
            <Options p={p} setup={setup.data} drive={drive} disabled={job.running} />
            {live ? (
              <Button variant="danger" icon={Square} onClick={() => void job.stop()}>
                Parar
              </Button>
            ) : (
              <Button variant="primary" icon={Play} busy={job.busy} disabled={job.running || (needsDrive(p.tab) && !drive)} onClick={() => void start()} {...(job.running && current ? { tip: `Aguarde o teste ${BENCHES[current].title} terminar` } : {})}>
                Iniciar
              </Button>
            )}
            <Numbers live={live} entry={entry} before={entry && previous(list, entry)} />
          </div>
        </div>
      </Card>
      {list.length > 0 && <History id={p.tab} list={list} shown={live ? null : (entry?.ts ?? null)} onPick={setPicked} onRemove={(e) => void remove(e)} />}
    </Page>
  )
}

const needsDrive = (id: BenchId) => id === 'memory' || id === 'disk'

function Tile({ id, last, selected, running, onSelect }: { id: BenchId; last: BenchEntry | undefined; selected: boolean; running: boolean; onSelect: () => void }) {
  const { title, icon: Icon } = BENCHES[id]
  const main = last && headline(last)
  return (
    <button
      type="button"
      role="tab"
      aria-selected={selected}
      onClick={onSelect}
      className={cn('card-surface flex min-w-0 flex-col items-start gap-2 p-4 text-left transition-colors', selected ? 'border-line-strong bg-pill' : 'hover:border-line-strong')}
    >
      <span className="flex w-full items-center gap-2 text-[13px] text-mute">
        <Icon size={16} strokeWidth={1.75} aria-hidden />
        <span className={cn('truncate', selected && 'text-ink')}>{title}</span>
      </span>
      <span className={cn('num text-[17px] leading-6 font-semibold', !main && 'font-normal text-faint')}>{running ? 'Rodando' : main ? metricText(main) : '—'}</span>
      <span className="text-[12px] text-mute">{running ? 'em andamento' : last ? ago(last.ts) : 'nunca testado'}</span>
    </button>
  )
}

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div>
      <div className="mb-1.5 text-[13px] text-mute">{label}</div>
      {children}
    </div>
  )
}

function Options({ p, setup, drive, disabled }: { p: Prefs; setup: BenchSetup | undefined; drive: string; disabled: boolean }) {
  const drives = (setup?.drives ?? []).map((d) => ({ value: d.letter, label: `${d.letter} ${d.label || d.model || 'Disco'} (${mem(d.free)} livres)` }))
  const pick = (
    <Field label="Unidade">
      <Select className="w-full" label="Unidade" options={drives} value={drive} disabled={disabled || !drives.length} onChange={(v) => set({ drive: v })} />
    </Field>
  )
  const body = () => {
    switch (p.tab) {
      case 'render':
        return (
          <>
            <Field label="Núcleos">
              <Segmented
                label="Núcleos"
                value={p.mode}
                onChange={(mode) => set({ mode })}
                options={[
                  { value: 'both', label: 'Todos e um' },
                  { value: 'multi', label: 'Todos' },
                  { value: 'single', label: 'Um' },
                ]}
              />
            </Field>
            <Field label={p.mode === 'both' ? 'Duração de cada parte' : 'Duração'}>
              <Segmented
                label="Duração"
                value={p.seconds}
                onChange={(seconds) => set({ seconds })}
                options={[
                  { value: 15, label: '15 s' },
                  { value: 60, label: '1 min' },
                  { value: 600, label: '10 min', tip: 'Mostra quanto o desempenho cai quando o PC esquenta' },
                ]}
              />
            </Field>
          </>
        )
      case 'scene':
        return (
          <>
            <Field label="Resolução">
              <Segmented
                label="Resolução"
                value={p.height}
                onChange={(height) => set({ height })}
                options={[
                  { value: 720, label: '720p' },
                  { value: 1080, label: '1080p' },
                  { value: 1440, label: '1440p' },
                  { value: 2160, label: '4K' },
                ]}
              />
            </Field>
            <Field label="Qualidade">
              <Segmented
                label="Qualidade"
                value={p.quality}
                onChange={(quality) => set({ quality })}
                options={[
                  { value: 'low', label: 'Baixo' },
                  { value: 'medium', label: 'Médio' },
                  { value: 'high', label: 'Alto' },
                  { value: 'ultra', label: 'Ultra' },
                ]}
              />
            </Field>
            <Field label="Duração">
              <Segmented
                label="Duração"
                value={p.sceneSeconds}
                onChange={(sceneSeconds) => set({ sceneSeconds })}
                options={[
                  { value: 15, label: '15 s' },
                  { value: 30, label: '30 s' },
                  { value: 60, label: '1 min' },
                ]}
              />
            </Field>
          </>
        )
      case 'physics':
        return (
          <Field label="Partículas">
            <Segmented
              label="Partículas"
              value={p.grains}
              onChange={(grains) => set({ grains })}
              options={[
                { value: 250_000, label: '250 mil' },
                { value: 500_000, label: '500 mil' },
                { value: 1_000_000, label: '1 milhão' },
              ]}
            />
          </Field>
        )
      case 'memory':
        return pick
      case 'disk':
        return (
          <>
            {pick}
            <Field label="Tamanho do arquivo">
              <Segmented
                label="Tamanho do arquivo"
                value={p.sizeMb}
                onChange={(sizeMb) => set({ sizeMb })}
                options={[
                  { value: 256, label: '256 MB' },
                  { value: 1024, label: '1 GB' },
                  { value: 4096, label: '4 GB', tip: 'Passa do cache rápido de alguns SSDs. Grava cerca de 13 GB no total.' },
                ]}
              />
            </Field>
          </>
        )
      case 'ai':
        return setup && <p className="text-[13px] text-mute">{setup.gpu ? `Placa testada: ${setup.gpu}` : 'Sem placa de vídeo dedicada: só a RAM será medida.'}</p>
    }
  }
  return (
    <fieldset disabled={disabled} className="flex flex-col gap-4 disabled:opacity-60">
      {body()}
    </fieldset>
  )
}

/** Área principal: imagem, curva ou tabela, conforme o teste. */
function View({ id, entry, before, live, frame }: { id: BenchId; entry: BenchEntry | null; before: BenchEntry | null; live: BenchStatus | null; frame: number }) {
  switch (id) {
    case 'render':
    case 'physics':
      return <FrameView version={frame}>{live ? 'Preparando a primeira imagem' : id === 'render' ? 'A cena aparece aqui enquanto é calculada' : 'As partículas aparecem aqui durante a simulação'}</FrameView>
    case 'memory':
      return <MemoryView points={live ? live.curve : (entry?.curve ?? [])} metrics={live ? live.live : (entry?.metrics ?? [])} before={live ? null : before} />
    case 'disk':
      return <DiskGrid metrics={live ? live.live : (entry?.metrics ?? [])} before={live ? null : before} active={live?.live.at(-1)?.id} />
    case 'ai':
      if (!live && entry?.models?.length) return <AiTable models={entry.models} />
      return <Blank>{live ? 'Medindo a velocidade da memória' : 'A lista de modelos aparece aqui depois do teste'}</Blank>
    case 'scene':
      return <SceneView entry={entry} before={before} live={live} />
  }
}

function Blank({ children }: { children: ReactNode }) {
  return <div className="flex min-h-[260px] flex-1 items-center justify-center rounded-lg bg-track px-8 text-center text-[13.5px] text-mute">{children}</div>
}

function SceneView({ entry, before, live }: { entry: BenchEntry | null; before: BenchEntry | null; live: BenchStatus | null }) {
  if (!live && !entry) return <Blank>A cena abre em uma janela própria, na resolução escolhida</Blank>
  const m = live ? live.live[0] : metric(entry!.metrics, 'fps')
  const low = live ? undefined : metric(entry!.metrics, 'low1')
  const old = before && metric(before.metrics, 'fps')
  return (
    <div className="flex min-h-[260px] flex-1 flex-col items-center justify-center rounded-lg bg-track px-8 text-center">
      <div className="num text-[64px] leading-[72px] font-semibold tracking-[-0.03em]">{m ? metricText({ ...m, unit: '' }) : '—'}</div>
      <div className="mt-1 text-[14px] text-mute">{live ? 'FPS agora' : 'FPS médio'}</div>
      {low && (
        <div className="num mt-4 text-[13.5px] text-mute">
          1% low de <span className="font-medium text-ink">{metricText(low)}</span>
          {m && old && (
            <>
              {' '}
              e média <DeltaText value={delta(m.value, old.value, false)} /> em relação à anterior
            </>
          )}
        </div>
      )}
      {!live && entry && (
        <div className="mt-1 text-[13px] text-mute">
          {entry.config}
          {entry.gpu && ` em ${entry.gpu}`}
        </div>
      )}
    </div>
  )
}

/** Memória e disco mostram os números na área principal. */
const inView = (id: BenchId) => id === 'memory' || id === 'disk'

function Numbers({ live, entry, before }: { live: BenchStatus | null; entry: BenchEntry | null; before: BenchEntry | null }) {
  if (live) {
    return inView(live.id!) || !live.live.length ? null : <MetricList metrics={live.live} before={null} />
  }
  if (!entry) return null
  return (
    <div>
      <div className="mb-1 flex items-baseline justify-between gap-3">
        <span className="font-medium">{entry.config}</span>
        <span className="shrink-0 text-[12.5px] text-mute" data-tip={dateTime(entry.ts)}>
          {ago(entry.ts)}
        </span>
      </div>
      {!inView(entry.id) && <MetricList metrics={entry.metrics} before={before} />}
      {before && <p className="mt-2 text-[12.5px] text-mute">Comparado com {dateTime(before.ts)}</p>}
    </div>
  )
}

function History({ id, list, shown, onPick, onRemove }: { id: BenchId; list: BenchEntry[]; shown: number | null; onPick: (ts: number) => void; onRemove: (e: BenchEntry) => void }) {
  const cols = BENCHES[id].columns.filter((c) => list.some((e) => metric(e.metrics, c)))
  return (
    <Card title="Histórico" subtitle="Clique em um resultado para ver os detalhes. A variação compara com o anterior feito nas mesmas opções.">
      <Table className="max-h-[420px]">
        <thead>
          <tr>
            <Th>Quando</Th>
            <Th>Opções</Th>
            {cols.map((c) => (
              <Th key={c} right>
                {SHORT[c]}
              </Th>
            ))}
            <Th right>Variação</Th>
            <Th aria-label="Ações" />
          </tr>
        </thead>
        <tbody>
          {[...list].reverse().map((e) => {
            const old = previous(list, e)
            const main = headline(e)
            const was = main && old && metric(old.metrics, main.id)
            return (
              <Tr key={e.ts} selected={e.ts === shown} onClick={() => onPick(e.ts)}>
                <Td className="num whitespace-nowrap">{dateTime(e.ts)}</Td>
                <Td className="text-mute">{e.config}</Td>
                {cols.map((c) => {
                  const m = metric(e.metrics, c)
                  return (
                    <Td key={c} right className={cn(!m && 'text-faint')}>
                      {m ? metricText(m) : '—'}
                    </Td>
                  )
                })}
                <Td right>{main && was ? <DeltaText value={delta(main.value, was.value, main.lower)} tip={`${main.label}: antes ${metricText(was)}`} /> : <span className="text-faint">—</span>}</Td>
                <Td right className="w-10">
                  <IconButton
                    icon={Trash2}
                    label="Apagar resultado"
                    onClick={(ev) => {
                      ev.stopPropagation()
                      onRemove(e)
                    }}
                  />
                </Td>
              </Tr>
            )
          })}
        </tbody>
      </Table>
    </Card>
  )
}
