import { RotateCcw } from 'lucide-react'
import { useRef, useState } from 'react'
import { Button, Card, cn, Empty, Meter, Resolve, SearchInput, Segmented, Toggle } from '@/components/ui'
import { t, useI18n } from '@/i18n'
import { fail } from '@/lib/fail'
import { facts, fold, mem, num, pct } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { toast } from '@/lib/toast'
import type { BackgroundApps, RunningApp } from '@/types/ipc'

type Row = RunningApp & { loses: string | null; open: boolean }

/** Closing a program smaller than this makes no difference. */
const SMALL = 8 * 1024 * 1024

export function Background() {
  const { t } = useI18n()
  const [scope, setScope] = useState<'hidden' | 'all'>('hidden')
  const [text, setText] = useState('')
  const q = useApi('optimizer.apps', undefined, { every: 4000 })
  return (
    <Card
      title={t('optimizer.background')}
      subtitle={t('optimizer.backgroundHint')}
      action={q.data && <Memory ram={q.data.ram} />}
    >
      <div className="mb-3 flex flex-wrap items-center gap-3">
        <SearchInput className="w-56" value={text} onChange={setText} placeholder={t('optimizer.search')} />
        <Segmented
          label={t('optimizer.which')}
          value={scope}
          onChange={setScope}
          options={[
            { value: 'hidden', label: t('optimizer.hidden') },
            { value: 'all', label: t('common.all') },
          ]}
        />
        {q.data && q.data.closed.length > 0 && (
          <Button className="ml-auto" icon={RotateCcw} onClick={() => void reopen([]).then(q.refresh)}>
            {t('optimizer.reopen', { n: q.data.closed.length })}
          </Button>
        )}
      </div>
      <Resolve q={q} loading={t('optimizer.looking')}>
        {(d) => <Programs d={d} all={scope === 'all'} text={text} onChange={q.refresh} />}
      </Resolve>
      <p className="mt-4 text-[13px] text-mute">{t('optimizer.cacheNote')}</p>
    </Card>
  )
}

function Memory({ ram }: { ram: BackgroundApps['ram'] }) {
  const { t } = useI18n()
  const used = (ram.used / ram.total) * 100
  return (
    <div className="w-52">
      <div className="num mb-1.5 flex justify-between text-[13px]">
        <span className="text-mute">{t('optimizer.ramInUse')}</span>
        <span>
          {t('common.gbOf', { used: num(ram.used / 1024 ** 3, 1), total: num(ram.total / 1024 ** 3, 1) })}
        </span>
      </div>
      <Meter value={used} label={t('optimizer.ramMeter', { n: pct(used) })} />
    </div>
  )
}

const reopen = async (apps: string[]) => {
  try {
    const failed = await api('optimizer.reopen', { apps })
    if (failed.length) toast.error(t('optimizer.notOpened', { n: failed.length, list: failed.join(', ') }))
  } catch (e) {
    fail(e)
  }
}

function Programs({ d, all, text, onChange }: { d: BackgroundApps; all: boolean; text: string; onChange: () => Promise<void> }) {
  const { t } = useI18n()
  const [busy, setBusy] = useState<string | null>(null)
  // The position of each program stays fixed: the list refreshes by itself and an item can't run away from the cursor.
  const order = useRef(new Map<string, number>())
  const list: Row[] = [...d.apps.map((a) => ({ ...a, open: true })), ...d.closed.map((a) => ({ ...a, loses: null, open: false }))]
  for (const a of list) if (!order.current.has(a.exe)) order.current.set(a.exe, order.current.size)
  const search = fold(text.trim())
  const small = list.filter((a) => a.open && !a.window && a.memory < SMALL).length
  const rows = list
    .filter((a) => (search ? fold(`${a.title} ${a.exe}`).includes(search) : all || !a.open || (!a.window && a.memory >= SMALL)))
    .sort((a, b) => order.current.get(a.exe)! - order.current.get(b.exe)!)
  const set = async (a: Row, on: boolean) => {
    setBusy(a.exe)
    try {
      if (on) await reopen([a.exe])
      else {
        const r = await api('optimizer.close', { apps: [a.exe] })
        if (r.kept.length) toast.info(t('optimizer.stillOpen', { name: a.title }))
        else toast.ok(t('optimizer.closed', { name: a.title, size: mem(r.freed) }))
      }
    } catch (e) {
      fail(e)
    }
    await onChange()
    setBusy(null)
  }
  if (!rows.length) return <Empty title={text ? t('optimizer.noMatch') : t('optimizer.nothing')}>{!all && !text && t('optimizer.nothingHint')}</Empty>
  return (
    <>
      <ul className="grid gap-x-8 md:grid-cols-2">
        {rows.map((a) => (
          <li key={a.exe} className={cn('flex items-center gap-4 border-b border-line-soft py-2.5', !a.open && 'text-mute')}>
            <div className="min-w-0 flex-1">
              <div className="truncate font-medium" data-tip={a.path}>
                {a.title}
              </div>
              <div className="truncate text-[12.5px] text-mute">
                {a.open ? facts([a.exe, a.window && t('optimizer.window'), a.loses]) : t('optimizer.closedByYou')}
              </div>
            </div>
            <span className="num shrink-0 text-right">{mem(a.memory)}</span>
            <Toggle label={t('optimizer.isOpen', { name: a.title })} checked={a.open} disabled={busy !== null} onChange={(on) => void set(a, on)} />
          </li>
        ))}
      </ul>
      {!all && !search && small > 0 && <p className="num mt-3 text-[13px] text-mute">{t('optimizer.small', { n: small })}</p>}
    </>
  )
}
