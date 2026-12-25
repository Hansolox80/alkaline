import { ScanSearch, Trash2 } from 'lucide-react'
import { useEffect, useState } from 'react'
import { Badge, Button, Card, Checkbox, IconButton, Meter } from '@/components/ui'
import { useI18n } from '@/i18n'
import { list, size } from '@/lib/format'
import { useJob } from '@/lib/job'
import { toast } from '@/lib/toast'
import type { AiScan } from '@/types/ai'
import { compared } from './describe'
import { removeModels } from './Inspector'
import { fileName, sourceName } from './shared'

/** Models saved more than once and what unfinished downloads left behind. */
export function Copies({ s, refresh }: { s: AiScan; refresh: () => Promise<void> }) {
  const { t } = useI18n()
  const nothing = !s.groups.length && !s.leftovers.length
  return (
    <Card title={t('ai.copies.title')} subtitle={t('ai.copies.about')}>
      {nothing ? (
        <p className="text-[13px] text-mute">{t('ai.copies.none')}</p>
      ) : (
        <div className="flex flex-col gap-6">
          {s.groups.length > 0 && <Groups s={s} refresh={refresh} />}
          {s.leftovers.length > 0 && <Leftovers s={s} refresh={refresh} />}
        </div>
      )}
    </Card>
  )
}

function Groups({ s, refresh }: { s: AiScan; refresh: () => Promise<void> }) {
  const { t } = useI18n()
  const job = useJob('ai.file', 'ai.fileStart', 'ai.fileStop', 400)
  /** The files of each copy in the comparison that this screen started. */
  const [asked, setAsked] = useState<string[][] | null>(null)
  const compare = async (paths: string[]) => {
    const copies = paths.map((p) => s.items.find((i) => i.path === p)?.files ?? [p])
    if (await job.start({ action: 'check', path: paths[0], also: paths.slice(1) })) setAsked(copies)
  }
  const d = job.data
  useEffect(() => {
    if (!asked || !d || d.running) return
    setAsked(null)
    // The list changes with what the comparison found, so the answer can't stay in it.
    void refresh()
    const found = compared(d.checked, asked)
    if (d.error) toast.error(d.error)
    else if (found) (found === 'same' ? toast.ok : toast.info)(t(`ai.copies.${found}`))
  }, [asked, d, refresh, t])
  const waste = s.groups.reduce((sum, g) => sum + g.bytes * (g.paths.length - 1), 0)
  return (
    <section>
      <h3 className="text-[13px] text-mute">{t('ai.copies.groups', { n: s.groups.length, size: size(waste) })}</h3>
      <ul className="mt-2 flex flex-col divide-y divide-line-soft">
        {s.groups.map((g) => {
          const working = job.running && d?.path === g.paths[0]
          return (
            <li key={g.paths[0]} className="py-3 first:pt-1 last:pb-0">
              <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
                <span className="num grow whitespace-nowrap font-medium">{t('ai.copies.each', { n: g.paths.length, size: size(g.bytes) })}</span>
                {g.sure ? (
                  <Badge tone="ok">{t('ai.copies.sure')}</Badge>
                ) : (
                  <>
                    <Badge tip={t('ai.copies.maybeTip')}>{t('ai.copies.maybe')}</Badge>
                    <Button size="sm" icon={ScanSearch} busy={working} disabled={job.running} onClick={() => void compare(g.paths)}>
                      {t('ai.copies.compare')}
                    </Button>
                  </>
                )}
              </div>
              {working && d && <Meter className="mt-2 h-1.5" value={d.done} max={d.total} label={t('common.progress')} />}
              <ul className="mt-1.5">
                {g.paths.map((p) => {
                  const f = s.items.find((i) => i.path === p)
                  return (
                    <li key={p} className="flex items-center gap-3 text-[13px]">
                      <span className="min-w-0 flex-1 truncate" data-tip={p}>
                        {f && <span className="mr-2 text-mute">{sourceName(t, f.source)}</span>}
                        {f?.name ?? fileName(p)}
                      </span>
                      <IconButton
                        icon={Trash2}
                        size={14}
                        label={f?.part ? t('ai.look.part', { names: list(f.tags) }) : g.sure ? t('ai.copies.delete') : t('ai.copies.compareFirst')}
                        disabled={!g.sure || job.running || f?.part}
                        onClick={() => void removeModels(t, f?.name ?? fileName(p), [p], f).then(refresh)}
                      />
                    </li>
                  )
                })}
              </ul>
            </li>
          )
        })}
      </ul>
    </section>
  )
}

function Leftovers({ s, refresh }: { s: AiScan; refresh: () => Promise<void> }) {
  const { t } = useI18n()
  const [marked, setMarked] = useState<string[]>([])
  const chosen = s.leftovers.filter((l) => marked.includes(l.path))
  const total = s.leftovers.reduce((sum, l) => sum + l.bytes, 0)
  const remove = async () => {
    const names = chosen.length === 1 ? fileName(chosen[0]!.path) : t('ai.copies.files', { n: chosen.length })
    if ((await removeModels(t, names, chosen.map((l) => l.path))).length) setMarked([])
    await refresh()
  }
  return (
    <section>
      <div className="flex items-center gap-3">
        <h3 className="min-w-0 flex-1 text-[13px] text-mute">{t('ai.copies.leftovers', { n: s.leftovers.length, size: size(total) })}</h3>
        <Button size="sm" icon={Trash2} disabled={!chosen.length} onClick={() => void remove()}>
          {t('ai.copies.deleteChosen')}
        </Button>
      </div>
      <ul className="mt-1.5 max-h-64 overflow-y-auto">
        {s.leftovers.map((l) => (
          <li key={l.path} className="flex items-center gap-3 border-b border-line-soft py-2 text-[13px] last:border-0">
            <Checkbox label={fileName(l.path)} checked={marked.includes(l.path)} onChange={(on) => setMarked((m) => (on ? [...m, l.path] : m.filter((x) => x !== l.path)))} />
            <span className="min-w-0 flex-1">
              <span className="block truncate" data-tip={l.path}>
                {fileName(l.path)}
              </span>
              <span className="block truncate text-[12.5px] text-mute">{`${sourceName(t, l.source)} · ${l.why === 'partial' ? t('ai.copies.partial') : t('ai.copies.orphan')}`}</span>
            </span>
            {l.recent && (
              <Badge tone="warn" tip={t('ai.copies.recentTip')}>
                {t('ai.copies.recent')}
              </Badge>
            )}
            <span className="num shrink-0">{size(l.bytes)}</span>
          </li>
        ))}
      </ul>
    </section>
  )
}
