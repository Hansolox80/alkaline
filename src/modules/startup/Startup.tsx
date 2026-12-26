import { CalendarClock, FolderOpen, Rocket, Store, Undo2, type LucideIcon } from 'lucide-react'
import { useMemo, useState } from 'react'
import { Badge, Card, cn, Empty, IconButton, Note, Page, Resolve, SearchInput, Segmented, Stat, Stats, Table, Td, Th, Toggle, Tr, useGrowing } from '@/components/ui'
import { t, useI18n, type PlainKey } from '@/i18n'
import { fail } from '@/lib/fail'
import { byName, date, duration, fold, num, size } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import type { StartupItem, StartupList } from '@/types/ipc'

const SOURCES: Record<StartupItem['source'], { label: PlainKey; icon: LucideIcon; tip: PlainKey }> = {
  run: { label: 'startup.run', icon: Rocket, tip: 'startup.runTip' },
  folder: { label: 'startup.folder', icon: FolderOpen, tip: 'startup.folderTip' },
  task: { label: 'startup.task', icon: CalendarClock, tip: 'startup.taskTip' },
  app: { label: 'startup.app', icon: Store, tip: 'startup.appTip' },
}
const IMPACT = { low: 'estimate.low', medium: 'estimate.medium', high: 'estimate.high' } as const

/** Windows doesn't measure every time, so an old measurement needs to say that it is old. */
function bootHint({ boot, impactNeedsAdmin }: StartupList): string {
  if (!boot) return impactNeedsAdmin ? t('startup.measuredAdmin') : t('startup.notMeasured')
  if (!boot.current) return t('startup.oldMeasure', { date: date(boot.ts) })
  return t('startup.afterDesktop', { time: duration(boot.afterDesktopMs), when: date(boot.ts) })
}

export default function StartupPage() {
  const { t } = useI18n()
  const q = useApi('startup.list')
  return (
    <Page title={t('nav.tools.startup.title')} subtitle={t('startup.subtitle')}>
      <Resolve q={q} loading={t('startup.loading')}>
        {(d) => <Content first={d} onChange={q.refresh} />}
      </Resolve>
    </Page>
  )
}

function Content({ first, onChange }: { first: StartupList; onChange: () => Promise<void> }) {
  const { t } = useI18n()
  const [scope, setScope] = useState<'all' | 'on' | 'off'>('all')
  const [text, setText] = useState('')
  const [busy, setBusy] = useState<string | null>(null)
  const d = first
  const on = d.items.filter((i) => i.enabled)
  const rows = useMemo(() => {
    const t = fold(text.trim())
    const list = d.items.filter((i) => (scope === 'all' || i.enabled === (scope === 'on')) && fold(`${i.name} ${i.publisher ?? ''} ${i.command}`).includes(t))
    // What weighs the most on startup comes first, then alphabetical order.
    const weight = (i: StartupItem) => (i.impact ? { low: 1, medium: 2, high: 3 }[i.impact.level] : 0)
    return list.sort((a, b) => weight(b) - weight(a) || byName(a.name, b.name))
  }, [d.items, scope, text])
  const set = async (i: StartupItem, enabled: boolean) => {
    setBusy(i.id)
    try {
      await api('startup.set', { id: i.id, on: enabled })
    } catch (e) {
      fail(e)
    }
    await onChange()
    setBusy(null)
  }
  const heavy = on.filter((i) => i.impact?.level === 'high').length
  const missing = on.filter((i) => i.missing).length
  const [most, end] = useGrowing(rows.length)
  return (
    <>
      <Card>
        <Stats className="grid-cols-2 lg:grid-cols-4">
          <Stat label={t('startup.opens')} value={num(on.length)} hint={t('startup.disabledCount', { n: d.items.length - on.length })} />
          <Stat label={t('startup.highImpact')} value={d.impactNeedsAdmin ? '—' : num(heavy)} hint={d.impactNeedsAdmin ? t('startup.impactAdmin') : t('startup.impactHint')} />
          <Stat label={t('startup.bootTime')} value={d.boot ? duration(d.boot.totalMs) : '—'} hint={bootHint(d)} />
          <Stat label={t('startup.removed')} value={num(missing)} hint={t('startup.removedHint')} />
        </Stats>
      </Card>
      <Card>
        <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
          <SearchInput className="w-64" value={text} onChange={setText} placeholder={t('optimizer.search')} />
          <Segmented
            label={t('startup.show')}
            value={scope}
            onChange={setScope}
            options={[
              { value: 'all', label: t('common.all') },
              { value: 'on', label: t('startup.enabled') },
              { value: 'off', label: t('startup.disabled') },
            ]}
          />
        </div>
        {rows.length === 0 ? (
          <Empty icon={Rocket} title={d.items.length ? t('startup.noMatch') : t('startup.none')} />
        ) : (
          <Table end={end}>
            <thead>
              <tr>
                <Th>{t('common.program')}</Th>
                <Th>{t('startup.source')}</Th>
                <Th right>{t('startup.impact')}</Th>
                <Th right>{t('startup.opensWith')}</Th>
              </tr>
            </thead>
            <tbody>
              {rows.slice(0, most).map((i) => (
                <Row key={i.id} i={i} busy={busy !== null} onSet={(v) => void set(i, v)} />
              ))}
            </tbody>
          </Table>
        )}
        <p className="num mt-4 text-[13px] text-mute">{t('startup.count', { n: rows.length })}</p>
      </Card>
      {d.items.some((i) => i.needsAdmin) && <Note>{t('startup.needsAdmin')}</Note>}
    </>
  )
}

function Row({ i, busy, onSet }: { i: StartupItem; busy: boolean; onSet: (on: boolean) => void }) {
  const { t } = useI18n()
  const s = SOURCES[i.source]
  const { path } = i
  return (
    <Tr className={cn(!i.enabled && 'text-mute')}>
      <Td className="w-full max-w-0">
        <div className="flex items-center gap-2">
          <span className="min-w-0 truncate font-medium">{i.name}</span>
          {i.missing && (
            <Badge tone="warn" tip={t('startup.missingTip')}>
              {t('startup.removed')}
            </Badge>
          )}
          {i.changed && (
            <Badge icon={Undo2} tip={t('startup.changedTip')}>
              {t('tuning.changed')}
            </Badge>
          )}
        </div>
        <div className="truncate text-[12.5px] text-mute" data-tip={i.command}>
          {[i.publisher, i.command].filter(Boolean).join(' · ')}
        </div>
      </Td>
      <Td className="whitespace-nowrap">
        <span className="flex items-center gap-2 text-mute" data-tip={t(s.tip)}>
          <s.icon size={14} strokeWidth={1.8} aria-hidden />
          <span>
            {t(s.label)}
            {i.machine && <span className="block text-[12.5px]">{t('startup.allUsers')}</span>}
          </span>
        </span>
      </Td>
      <Td right className="whitespace-nowrap">
        {i.impact ? (
          <span className={cn(i.impact.level === 'high' && i.enabled && 'text-warn')} data-tip={t('startup.impactTip', { cpu: num(i.impact.cpuMs), disk: size(i.impact.diskBytes) })}>
            {t(IMPACT[i.impact.level])}
          </span>
        ) : (
          <span className="text-mute">—</span>
        )}
      </Td>
      <Td right>
        <span className="flex items-center justify-end gap-2">
          {path && !i.missing && path.includes('\\') && <IconButton icon={FolderOpen} label={t('startup.openFolder', { name: i.name })} onClick={() => void api('app.reveal', { target: path }).catch(fail)} />}
          <Toggle label={t('startup.toggle', { name: i.name })} checked={i.enabled} disabled={busy} onChange={onSet} />
        </span>
      </Td>
    </Tr>
  )
}
