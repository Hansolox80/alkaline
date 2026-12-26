import { Camera, Check, Circle, LoaderCircle, Pencil, Plus, Square, Trash2, TriangleAlert, X, type LucideIcon } from 'lucide-react'
import { Fragment, useEffect, useMemo, useState } from 'react'
import { ask, Button, Card, cn, DeltaText, Empty, IconButton, Meter, Modal, Note, Page, Resolve, Table, Td, TextInput, Th, Toggle, Tr } from '@/components/ui'
import { t, useI18n, type PlainKey } from '@/i18n'
import { dateTime } from '@/lib/format'
import { api, errorText, useApi } from '@/lib/ipc'
import { useJob } from '@/lib/job'
import { gap, metricText } from '@/lib/measure'
import { toast } from '@/lib/toast'
import type { Fact, Snap, SnapStatus } from '@/types/ipc'
import { compareSnaps, find, GROUPS, highlights, type Block, type Row } from './compare'
import { NewSnapshot } from './NewSnapshot'

export default function SnapshotsPage() {
  const { t } = useI18n()
  const q = useApi('snapshots.list')
  const job = useJob('snapshots.status', 'snapshots.start', 'snapshots.stop', 400)
  const [creating, setCreating] = useState(false)
  const [editing, setEditing] = useState<Snap | null>(null)
  const [pair, setPair] = useState<{ a: string | null; b: string | null }>({ a: null, b: null })
  const list = q.data ?? []
  const s = job.data

  const saved = s?.saved
  const { refresh } = q
  useEffect(() => {
    if (!saved) return
    // A new snapshot enters the comparison with the previous one.
    setPair({ a: null, b: null })
    void refresh()
  }, [saved, refresh])

  const b = list.find((x) => x.id === pair.b) ?? list.at(-1) ?? null
  const a = list.find((x) => x.id === pair.a && x !== b) ?? (b ? (list[list.indexOf(b) - 1] ?? list.findLast((x) => x !== b) ?? null) : null)

  const pick = (side: 'a' | 'b', id: string) => {
    const now = { a: a?.id ?? null, b: b?.id ?? null }
    const other = side === 'a' ? 'b' : 'a'
    // Choosing the same one for both sides swaps the places.
    setPair({ ...now, [side]: id, ...(now[other] === id ? { [other]: now[side] } : {}) })
  }
  const remove = async (x: Snap) => {
    if (!(await ask({ title: t('snapshots.deleteTitle', { name: x.name }), body: t('snapshots.deleteBody'), confirm: t('common.delete'), danger: true }))) return
    await api('snapshots.delete', { id: x.id }).catch((e: unknown) => toast.error(errorText(e)))
    await refresh()
  }

  const create = (
    <Button variant="primary" icon={Plus} disabled={job.running} onClick={() => setCreating(true)}>
      {t('snapshots.new')}
    </Button>
  )
  return (
    <Page title={t('nav.bench.snapshots.title')} subtitle={t('snapshots.subtitle')} action={list.length || job.running ? create : undefined}>
      {s && job.running && <Running s={s} onStop={() => void job.stop()} />}
      {s && !job.running && s.error && <Note tone="crit">{s.error}</Note>}
      {s && !job.running && s.stopped && <Note>{t('snapshots.stopped')}</Note>}
      <Resolve q={q}>
        {() =>
          list.length === 0 ? (
            !job.running && (
              <Card>
                <Empty icon={Camera} title={t('snapshots.none')} action={create}>
                  {t('snapshots.noneHint')}
                </Empty>
              </Card>
            )
          ) : (
            <>
              <List list={list} a={a} b={b} onPick={pick} onEdit={setEditing} onRemove={(x) => void remove(x)} />
              {b && <Compare a={a} b={b} />}
            </>
          )
        }
      </Resolve>
      {creating && <NewSnapshot onClose={() => setCreating(false)} onStarted={() => void job.refresh()} />}
      {editing && <Edit snap={editing} onClose={() => setEditing(null)} onSaved={() => void refresh()} />}
    </Page>
  )
}

const STEP: Record<SnapStatus['steps'][number]['state'], [LucideIcon, string]> = {
  waiting: [Circle, 'text-faint'],
  running: [LoaderCircle, 'text-ink'],
  done: [Check, 'text-ok-2'],
  failed: [X, 'text-warn'],
}

function Running({ s, onStop }: { s: SnapStatus; onStop: () => void }) {
  const { t } = useI18n()
  return (
    <Card
      title={t('snapshots.measuring')}
      action={
        <Button variant="danger" icon={Square} onClick={onStop}>
          {t('common.stop')}
        </Button>
      }
    >
      <ol className="flex flex-col gap-2.5">
        {s.steps.map((x) => {
          const [Icon, tone] = STEP[x.state]
          return (
            <li key={x.title} className="flex items-center gap-3">
              <Icon size={16} strokeWidth={2} className={cn('shrink-0', tone)} aria-hidden />
              <span className={cn(x.state === 'waiting' && 'text-mute')}>{x.title}</span>
              {x.state === 'running' && s.detail && <span className="text-[13px] text-mute">{s.detail}</span>}
            </li>
          )
        })}
      </ol>
      <Meter className="mt-4" label={t('snapshots.stepProgress')} value={s.progress * 100} />
    </Card>
  )
}

const TEMPS: [PlainKey, RegExp][] = [
  ['snapshots.cpuIdle', /^idle\.cpu\.temp$/],
  ['snapshots.gpuIdle', /^idle\.gpu\.temp$/],
  ['snapshots.cpuLoad', /^load\..*\.cpu\.temp$/],
  ['snapshots.gpuLoad', /^load\..*\.gpu\.temp$/],
]

function List({ list, a, b, onPick, onEdit, onRemove }: { list: Snap[]; a: Snap | null; b: Snap | null; onPick: (side: 'a' | 'b', id: string) => void; onEdit: (s: Snap) => void; onRemove: (s: Snap) => void }) {
  const { t } = useI18n()
  const radio = (side: 'a' | 'b', x: Snap) => (
    <input type="radio" name={`side-${side}`} aria-label={`${side === 'a' ? t('snapshots.before') : t('snapshots.after')}: ${x.name}`} checked={(side === 'a' ? a : b) === x} onChange={() => onPick(side, x.id)} className="size-4 cursor-pointer align-middle accent-(--ink)" />
  )
  // Only the measurements that exist: without Admin, for example, there is no CPU temperature.
  const columns = TEMPS.filter(([, id]) => list.some((x) => find(x, id)?.value !== undefined))
  const value = (f: Fact | undefined) => (f?.value === undefined ? <span className="text-faint">—</span> : metricText({ value: f.value, unit: f.unit ?? '' }))
  return (
    <Card>
      <Table className="max-h-[300px]">
        <thead>
          <tr>
            {list.length > 1 && (
              <>
                <Th className="w-16">{t('snapshots.before')}</Th>
                <Th className="w-16">{t('snapshots.after')}</Th>
              </>
            )}
            <Th>{t('common.name')}</Th>
            {columns.map(([title]) => (
              <Th key={title} right>
                {t(title)}
              </Th>
            ))}
            <Th aria-label={t('common.actions')} />
          </tr>
        </thead>
        <tbody>
          {[...list].reverse().map((x) => (
            <Tr key={x.id}>
              {list.length > 1 && (
                <>
                  <Td>{radio('a', x)}</Td>
                  <Td>{radio('b', x)}</Td>
                </>
              )}
              <Td className="w-full max-w-0">
                <div className="truncate font-medium">{x.name}</div>
                <div className="num truncate text-[12.5px] text-mute" data-tip={x.note || undefined}>
                  {dateTime(x.ts)}
                  {x.note && `. ${x.note}`}
                </div>
              </Td>
              {columns.map(([title, id]) => (
                <Td key={title} right>
                  {value(find(x, id))}
                </Td>
              ))}
              <Td right className="w-20">
                <IconButton icon={Pencil} label={t('snapshots.rename', { name: x.name })} onClick={() => onEdit(x)} />
                <IconButton icon={Trash2} label={t('common.deleteName', { name: x.name })} onClick={() => onRemove(x)} />
              </Td>
            </Tr>
          ))}
        </tbody>
      </Table>
    </Card>
  )
}

function Edit({ snap, onClose, onSaved }: { snap: Snap; onClose: () => void; onSaved: () => void }) {
  const { t } = useI18n()
  const [name, setName] = useState(snap.name)
  const [note, setNote] = useState(snap.note)
  const save = async () => {
    try {
      await api('snapshots.rename', { id: snap.id, name, note })
      onSaved()
      onClose()
    } catch (e) {
      toast.error(errorText(e))
    }
  }
  return (
    <Modal
      title={t('snapshots.edit')}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>{t('common.cancel')}</Button>
          <Button variant="primary" disabled={!name.trim()} onClick={() => void save()}>
            {t('common.save')}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3 pt-2">
        <TextInput className="w-full" aria-label={t('common.name')} value={name} maxLength={80} autoFocus onChange={(e) => setName(e.target.value)} />
        <TextInput className="w-full" aria-label={t('snapshots.note')} placeholder={t('snapshots.notePlaceholder')} value={note} maxLength={400} onChange={(e) => setNote(e.target.value)} />
      </div>
    </Modal>
  )
}

function text(f: Fact | undefined): string | null {
  if (!f) return null
  return f.text ?? (f.value === undefined ? null : metricText({ value: f.value, unit: f.unit ?? '' }))
}

function Diff({ row }: { row: Row }) {
  const { t } = useI18n()
  const { delta: d, a, b } = row
  if (!d || !b) {
    if (!row.changed) return <span className="text-faint">{t('snapshots.same')}</span>
    return <span className="text-mute">{!a ? t('snapshots.onlySecond') : !b ? t('snapshots.onlyFirst') : t('snapshots.changed')}</span>
  }
  const neutral = b.better ? d : { ...d, verdict: 'same' as const }
  return (
    <>
      <span className={cn(!row.changed && 'text-mute')}>{gap(b.value!, a!.value!, b.unit ?? '')}</span>
      {/* A percentage of a percentage is confusing: for usage, the difference is enough. */}
      {b.unit !== '%' && <DeltaText className="ml-3 inline-block w-14" value={neutral} />}
    </>
  )
}

function Compare({ a, b }: { a: Snap | null; b: Snap }) {
  const { t } = useI18n()
  const [only, setOnly] = useState(false)
  const all = useMemo(() => compareSnaps(a, b), [a, b])
  const blocks = only && a ? all.map((x) => ({ ...x, rows: x.rows.filter((r) => r.changed) })).filter((x) => x.rows.length) : all
  const top = highlights(all)
  const remarks = [...(a ? [a] : []), b].flatMap((x) => x.remarks.map((r) => [x, r] as const))
  return (
    <Card
      title={a ? t('snapshots.comparison') : b.name}
      subtitle={a ? t('snapshots.pair', { a: a.name, aWhen: dateTime(a.ts), b: b.name, bWhen: dateTime(b.ts) }) : t('snapshots.oneOnly')}
      action={
        a && (
          <label className="flex items-center gap-2.5 text-[13px] text-mute">
            {t('snapshots.onlyChanged')}
            <Toggle label={t('snapshots.onlyChanged')} checked={only} onChange={setOnly} />
          </label>
        )
      }
    >
      {top.length > 0 && (
        <div className="mb-5 grid grid-cols-2 gap-3 xl:grid-cols-4">
          {top.map(({ block, row }) => (
            <div key={row.id} className="min-w-0 rounded-lg border border-line px-4 py-3">
              <div className="truncate text-[12.5px] text-mute" data-tip={block.section || undefined}>
                {row.label}, {block.group === 'scores' ? block.section.split(' · ')[0] : t(GROUPS[block.group]).toLowerCase()}
              </div>
              <div className="num mt-1 flex items-baseline gap-2.5">
                <span className="text-[22px] leading-7 font-semibold tracking-[-0.01em]">{gap(row.b!.value!, row.a!.value!, row.b!.unit ?? '')}</span>
                <DeltaText value={row.delta!} />
              </div>
            </div>
          ))}
        </div>
      )}
      {remarks.length > 0 && (
        <div className="mb-4 flex flex-col gap-2">
          {remarks.map(([x, r]) => (
            <Note key={x.id + r} icon={TriangleAlert} tone="warn">
              <span className="font-medium">{x.name}:</span> {r}
            </Note>
          ))}
        </div>
      )}
      {blocks.length === 0 ? (
        <p className="py-6 text-center text-mute">{t('snapshots.nothing')}</p>
      ) : (
        <Table>
          <thead>
            <tr>
              <Th className="w-[30%]" />
              {a && <Th className="w-[27%] max-w-0 truncate">{a.name}</Th>}
              <Th className="w-[27%] max-w-0 truncate">{a ? b.name : t('snapshots.value')}</Th>
              {a && <Th right>{t('snapshots.difference')}</Th>}
            </tr>
          </thead>
          <tbody>
            {blocks.map((x, i) => (
              <Fragment key={x.group + x.section}>
                <Head block={x} first={blocks[i - 1]?.group !== x.group} span={a ? 4 : 2} />
                {x.rows.map((r) => (
                  <Tr key={r.id}>
                    <Td className="max-w-0 truncate text-mute">{r.label}</Td>
                    {a && <Td className="num max-w-0 truncate">{text(r.a) ?? <span className="text-faint">—</span>}</Td>}
                    <Td className={cn('num max-w-0 truncate', r.changed && 'font-medium')}>{text(r.b) ?? <span className="text-faint">—</span>}</Td>
                    {a && (
                      <Td right>
                        <Diff row={r} />
                      </Td>
                    )}
                  </Tr>
                ))}
              </Fragment>
            ))}
          </tbody>
        </Table>
      )}
    </Card>
  )
}

function Head({ block, first, span }: { block: Block; first: boolean; span: number }) {
  return (
    <tr>
      <th colSpan={span} scope="colgroup" className={cn('border-b border-line px-1 pb-2 text-left font-medium', first ? 'pt-6' : 'pt-4')}>
        {first && <span className="text-[14px]">{t(GROUPS[block.group])}</span>}
        {block.section && <span className={cn('text-[13px] font-normal text-mute', first && 'ml-2.5')}>{block.section}</span>}
      </th>
    </tr>
  )
}
