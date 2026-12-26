import { BrushCleaning, FolderOpen, RefreshCw, Square } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { ask, Badge, Button, Card, Checkbox, cn, Empty, ErrorNote, IconButton, Loading, Note, Page, Stat, Stats } from '@/components/ui'
import { useI18n, type PlainKey } from '@/i18n'
import { fail } from '@/lib/fail'
import { num, size } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import type { CleanerStatus, CleanItem } from '@/types/ipc'
import { canClean, isChosen, type Touched } from './choice'

const GROUPS: { id: CleanItem['group']; title: PlainKey | 'Windows Update'; hint: PlainKey }[] = [
  { id: 'shaders', title: 'cleaner.shaders', hint: 'cleaner.shadersHint' },
  { id: 'temp', title: 'cleaner.temp', hint: 'cleaner.tempHint' },
  { id: 'update', title: 'Windows Update', hint: 'cleaner.updateHint' },
  { id: 'optional', title: 'cleaner.optional', hint: 'cleaner.optionalHint' },
]

export default function CleanerPage() {
  const { t } = useI18n()
  const [active, setActive] = useState(true)
  const q = useApi('cleaner.status', undefined, { every: active ? 400 : undefined })
  const s = q.data
  const running = s?.running ?? false
  if (s && running !== active) setActive(running)
  const [touched, setTouched] = useState<Touched>({})
  const { refresh } = q

  const scan = async () => {
    await api('cleaner.start').catch(fail)
    await refresh()
  }
  // The first measurement is automatic: it only reads sizes.
  const started = useRef(false)
  useEffect(() => {
    if (!s || started.current) return
    started.current = true
    if (!s.scanned && !s.running) void api('cleaner.start').then(refresh, fail)
  }, [s, refresh])

  const items = s?.items ?? []
  const open = items.filter(canClean)
  const chosen = items.filter((i) => isChosen(i, touched))
  const total = chosen.reduce((t, i) => t + i.bytes, 0)
  const clean = async () => {
    const names = (l: CleanItem[]) => l.map((i) => i.title).join(', ')
    const gone = chosen.filter((i) => i.optional)
    const ok = await ask({
      title: t('cleaner.askTitle', { size: size(total) }),
      body: t(gone.length ? 'cleaner.askGone' : 'cleaner.askBody', { n: chosen.reduce((t, i) => t + i.files, 0), list: names(chosen), gone: names(gone) }),
      confirm: t('common.clean'),
    })
    if (!ok) return
    await api('cleaner.clean', { ids: chosen.map((i) => i.id) }).catch(fail)
    await refresh()
  }
  return (
    <Page
      title={t('nav.tools.cleaner.title')}
      subtitle={t('cleaner.subtitle')}
      action={
        running ? (
          <Button icon={Square} onClick={() => void api('cleaner.stop').then(refresh, fail)}>
            {t('common.stop')}
          </Button>
        ) : (
          <Button icon={RefreshCw} disabled={!s} onClick={() => void scan()}>
            {t('cleaner.again')}
          </Button>
        )
      }
    >
      {!s ? (
        <Card>{q.error ? <ErrorNote error={q.error} onRetry={() => void refresh()} /> : <Loading />}</Card>
      ) : (
        <>
          <Card>
            <div className="flex flex-wrap items-center justify-between gap-6">
              <div>
                <div className="text-[13px] text-mute">{running ? (s.phase === 'clean' ? t('cleaner.cleaning') : t('cleaner.calculating')) : t('cleaner.canFree')}</div>
                <div className="num mt-1 text-[34px] leading-10 font-semibold">{s.scanned ? size(total) : '—'}</div>
                <div className="mt-1 text-[13px] text-mute">{running ? (s.current ?? t('cleaner.looking')) : s.scanned ? t('cleaner.chosen', { n: chosen.length, total: num(open.length) }) : t('cleaner.nothingYet')}</div>
              </div>
              <Button variant="primary" icon={BrushCleaning} busy={running && s.phase === 'clean'} disabled={running || !chosen.length} onClick={() => void clean()}>
                {t('library.clean', { size: chosen.length ? size(total) : '' })}
              </Button>
            </div>
          </Card>
          {s.result && !running && <Result r={s.result} />}
          {items.some((i) => i.needsAdmin) && (
            <Note
              action={
                <Button size="sm" onClick={() => void elevate()}>
                  {t('common.restartAsAdmin')}
                </Button>
              }
            >
              {t('cleaner.needsAdmin')}
            </Note>
          )}
          {s.scanned && items.length === 0 && (
            <Card>
              <Empty title={t('cleaner.none')} />
            </Card>
          )}
          {GROUPS.map((g) => {
            const list = items.filter((i) => i.group === g.id)
            return (
              list.length > 0 && (
                <Card key={g.id} title={g.title === 'Windows Update' ? g.title : t(g.title)} subtitle={t(g.hint)}>
                  <ul>
                    {list.map((i) => (
                      <Item key={i.id} i={i} checked={isChosen(i, touched)} disabled={running} onChange={(on) => setTouched((x) => ({ ...x, [i.id]: on }))} />
                    ))}
                  </ul>
                </Card>
              )
            )
          })}
        </>
      )}
    </Page>
  )
}

function Item({ i, checked, disabled, onChange }: { i: CleanItem; checked: boolean; disabled: boolean; onChange: (on: boolean) => void }) {
  const { t } = useI18n()
  const idle = !canClean(i)
  const path = i.paths[0]
  return (
    <li className={cn('flush-end flex items-center gap-4 border-b border-line-soft py-3 first:pt-0 last:border-0 last:pb-0', idle && 'text-mute')}>
      <Checkbox label={i.title} checked={checked} disabled={disabled || idle} onChange={onChange} />
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-2">
          <span className="font-medium">{i.title}</span>
          {i.needsAdmin && <Badge>{t('sensor.requiresAdminShort')}</Badge>}
        </div>
        <p className="text-[13px] text-mute">{i.detail}</p>
      </div>
      <div className="num shrink-0 text-right">
        <div className="font-medium">{i.needsAdmin && i.bytes === 0 ? '—' : size(i.bytes)}</div>
        <div className="text-[12.5px] text-mute">
          {t('common.files', { n: i.files })}
          {i.recent > 0 && t('cleaner.recent', { n: num(i.recent) })}
        </div>
      </div>
      <IconButton
        icon={FolderOpen}
        label={t('library.open', { path: path ?? i.title })}
        onClick={() => void (path ? api('app.reveal', { target: path }) : api('app.open', { target: 'shell:RecycleBinFolder' })).catch(fail)}
      />
    </li>
  )
}

function Result({ r }: { r: NonNullable<CleanerStatus['result']> }) {
  const { t } = useI18n()
  return (
    <Card title={t('cleaner.last')}>
      <Stats className="grid-cols-2 lg:grid-cols-4">
        <Stat label={t('cleaner.freed')} value={size(r.freed.bytes)} hint={t('cleaner.deleted', { n: r.freed.files })} />
        <Stat label={t('cleaner.kept')} value={t('common.files', { n: r.freed.kept })} hint={r.freed.kept ? t('cleaner.keptHint', { size: size(r.freed.keptBytes) }) : t('cleaner.nothingInUse')} />
        <Stat label={t('cleaner.freeNow')} value={size(r.freeAfter)} hint={t('cleaner.before', { size: size(r.freeBefore) })} />
        <Stat label={t('cleaner.biggest')} value={r.items.length ? size(Math.max(...r.items.map((i) => i.bytes))) : '—'} hint={[...r.items].sort((a, b) => b.bytes - a.bytes)[0]?.title} />
      </Stats>
    </Card>
  )
}
