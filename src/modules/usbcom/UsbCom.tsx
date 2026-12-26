import { Bluetooth, Camera, Gamepad2, HardDrive, Headphones, Mouse, Network, Printer, RefreshCw, Smartphone, Trash2, Undo2, Unlink, Usb, Cable, type LucideIcon } from 'lucide-react'
import { useEffect, useState } from 'react'
import { ask, Badge, Button, Card, Checkbox, cn, Empty, Meter, Note, Page, Resolve, SearchInput, Segmented, Stat, Stats, Table, Td, Th, Tr, useGrowing } from '@/components/ui'
import { useI18n, type PlainKey } from '@/i18n'
import { useApp } from '@/lib/app'
import { fail } from '@/lib/fail'
import { ago, facts, fold, num } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import { toast } from '@/lib/toast'
import type { DeviceKind, UsbGroup, UsbList } from '@/types/ipc'

const KINDS: Record<DeviceKind, { icon: LucideIcon; label: PlainKey }> = {
  serial: { icon: Cable, label: 'usbcom.serial' },
  storage: { icon: HardDrive, label: 'usbcom.storage' },
  audio: { icon: Headphones, label: 'usbcom.audio' },
  camera: { icon: Camera, label: 'usbcom.camera' },
  input: { icon: Mouse, label: 'usbcom.input' },
  phone: { icon: Smartphone, label: 'usbcom.phone' },
  network: { icon: Network, label: 'usbcom.network' },
  printer: { icon: Printer, label: 'usbcom.printer' },
  other: { icon: Usb, label: 'usbcom.other' },
}

export default function UsbComPage() {
  const { t } = useI18n()
  const q = useApi('usbcom.list')
  const [working, setWorking] = useState(false)
  const job = useApi('usbcom.status', undefined, { every: working ? 300 : undefined })
  const running = job.data?.running ?? false
  const { refresh } = q
  // When it ends, the list is read again and the errors show up.
  useEffect(() => {
    if (!working || running) return
    setWorking(false)
    const failed = job.data?.failed ?? []
    if (failed.length) toast.error(`${t('usbcom.failed', { n: failed.length })}: ${failed.slice(0, 3).join('; ')}`)
    void refresh()
  }, [working, running, job.data, refresh])
  const act = async (f: () => Promise<unknown>) => {
    try {
      await f()
      await job.refresh()
      setWorking(true)
    } catch (e) {
      fail(e)
    }
  }
  const undo = q.data?.undo ?? 0
  return (
    <Page
      title={t('usbcom.title')}
      subtitle={t('usbcom.subtitle')}
      action={
        <div className="flex gap-2">
          {undo > 0 && (
            <Button icon={Undo2} disabled={running} onClick={() => void act(() => api('usbcom.undo'))}>
              {t('usbcom.undo')}
            </Button>
          )}
          <Button icon={RefreshCw} disabled={running} onClick={() => void refresh()}>
            {t('usbcom.refresh')}
          </Button>
        </div>
      }
    >
      {running && job.data && (
        <Card>
          <div className="num mb-2 flex justify-between text-[13.5px]">
            <span className="truncate">{job.data.current ?? t('common.preparing')}</span>
            <span className="text-mute">
              {t('usbcom.progress', { n: num(job.data.done), total: num(job.data.total) })}
            </span>
          </div>
          <Meter value={job.data.done} max={Math.max(1, job.data.total)} label={t('common.progress')} />
        </Card>
      )}
      <Resolve q={q} loading={t('usbcom.loading')}>
        {(d) => <Content d={d} busy={running} onAct={act} onChange={refresh} />}
      </Resolve>
    </Page>
  )
}

function Content({ d, busy, onAct, onChange }: { d: UsbList; busy: boolean; onAct: (f: () => Promise<unknown>) => Promise<void>; onChange: () => Promise<void> }) {
  const { t } = useI18n()
  const elevated = useApp()?.elevated ?? false
  const [scope, setScope] = useState<'absent' | 'all'>('absent')
  const [text, setText] = useState('')
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set())
  const absent = d.groups.filter((g) => !g.present)
  const stuck = d.ports.filter((p) => p.state === 'stuck')
  const chosen = absent.filter((g) => picked.has(g.id))
  const rows = d.groups.filter((g) => (scope === 'all' || !g.present) && fold(`${g.name} ${g.manufacturer ?? ''} ${g.ports.map((p) => `COM${p}`).join(' ')}`).includes(fold(text.trim())))
  const [most, end] = useGrowing(rows.length)
  const selectable = rows.filter((g) => !g.present)
  const all = selectable.length > 0 && selectable.every((g) => picked.has(g.id))
  const toggle = (ids: string[], on: boolean) =>
    setPicked((s) => {
      const n = new Set(s)
      for (const id of ids) if (on) n.add(id)
      else n.delete(id)
      return n
    })
  const remove = async () => {
    const bt = chosen.filter((g) => g.bluetooth).length
    const ok = await ask({
      title: t('usbcom.askTitle', { n: chosen.length }),
      body: t('usbcom.askBody', { bt: bt ? t('usbcom.bluetooth', { n: bt }) : '' }),
      confirm: t('usbcom.remove'),
      danger: true,
    })
    if (!ok) return
    await onAct(() => api('usbcom.remove', { ids: chosen.map((g) => g.id) }))
    setPicked(new Set())
  }
  const free = async () => {
    try {
      await api('usbcom.free', { ports: stuck.map((p) => p.number) })
      toast.ok(`${t('usbcom.freed', { n: stuck.length })}.`)
    } catch (e) {
      fail(e)
    }
    await onChange()
  }
  return (
    <>
      <Card>
        <Stats className="grid-cols-2 lg:grid-cols-4">
          <Stat label={t('usbcom.connected')} value={num(d.groups.length - absent.length)} hint={t('usbcom.connectedHint')} />
          <Stat label={t('usbcom.absent')} value={num(absent.length)} hint={t('usbcom.absentHint')} />
          <Stat label={t('usbcom.reserved')} value={num(d.ports.length)} hint={d.ports.length ? d.ports.map((p) => `COM${p.number}`).join(', ') : t('usbcom.noPorts')} />
          <Stat label={t('usbcom.stuck')} value={num(stuck.length)} tone={stuck.length ? 'warn' : 'neutral'} hint={stuck.length ? t('usbcom.stuckHint', { n: stuck.length, list: stuck.map((p) => `COM${p.number}`).join(', ') }) : t('usbcom.noStuck')} />
        </Stats>
      </Card>
      {!elevated && (
        <Note
          action={
            <Button size="sm" onClick={() => void elevate()}>
              {t('common.restartAsAdmin')}
            </Button>
          }
        >
          {t('usbcom.needsAdmin')}
        </Note>
      )}
      <Card>
        <div className="mb-4 flex flex-wrap items-center gap-3">
          <SearchInput className="w-60" value={text} onChange={setText} placeholder={t('usbcom.search')} />
          <Segmented
            label={t('startup.show')}
            value={scope}
            onChange={setScope}
            options={[
              { value: 'absent', label: t('usbcom.onlyAbsent') },
              { value: 'all', label: t('common.all') },
            ]}
          />
          <div className="ml-auto flex gap-2">
            <Button icon={Unlink} disabled={!elevated || busy || !stuck.length} onClick={() => void free()}>
              {t('usbcom.free')}
            </Button>
            <Button variant="danger" icon={Trash2} disabled={!elevated || busy || !chosen.length} onClick={() => void remove()}>
              {chosen.length ? t('usbcom.removeSelected', { n: chosen.length }) : t('usbcom.removePicked')}
            </Button>
          </div>
        </div>
        {rows.length === 0 ? (
          <Empty icon={Usb} title={text ? t('drivers.noMatch') : t('usbcom.none')}>
            {!text && t('usbcom.noneHint')}
          </Empty>
        ) : (
          <Table end={end} className="@container">
            <thead>
              <tr>
                <Th className="w-9">
                  <Checkbox label={t('usbcom.selectAll')} checked={all} indeterminate={!all && selectable.some((g) => picked.has(g.id))} disabled={!selectable.length} onChange={(on) => toggle(selectable.map((g) => g.id), on)} />
                </Th>
                <Th>{t('common.device')}</Th>
                <Th>{t('usbcom.ports')}</Th>
                <Th right className="@max-2xl:hidden">
                  {t('usbcom.lastSeen')}
                </Th>
                <Th right>{t('common.state')}</Th>
              </tr>
            </thead>
            <tbody>
              {rows.slice(0, most).map((g) => (
                <Row key={g.id} g={g} checked={picked.has(g.id)} onCheck={(on) => toggle([g.id], on)} />
              ))}
            </tbody>
          </Table>
        )}
      </Card>
    </>
  )
}

function Row({ g, checked, onCheck }: { g: UsbGroup; checked: boolean; onCheck: (on: boolean) => void }) {
  const { t } = useI18n()
  const k = g.kind === 'input' && /control|gamepad|xbox/i.test(g.name) ? { ...KINDS.input, icon: Gamepad2 } : KINDS[g.kind]
  return (
    <Tr selected={checked}>
      <Td>{!g.present && <Checkbox label={t('usbcom.select', { name: g.name })} checked={checked} onChange={onCheck} />}</Td>
      <Td className="w-full max-w-0">
        <div className="flex items-center gap-3">
          <k.icon size={16} strokeWidth={1.7} className="shrink-0 text-mute" aria-label={t(k.label)} />
          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <span className="truncate font-medium">{g.name}</span>
              {g.bluetooth && <Bluetooth size={13} className="shrink-0 text-mute" aria-label="Bluetooth" />}
            </div>
            <div className="truncate text-[12.5px] text-mute" data-tip={g.parts.map((p) => p.instanceId).join('\n')}>
              {facts([g.apart, g.manufacturer, t('usbcom.parts', { n: g.parts.length })])}
              {/* In a narrow window, without a column of its own. */}
              {g.lastSeen !== null && <span className="@2xl:hidden">{` · ${ago(g.lastSeen)}`}</span>}
            </div>
          </div>
        </div>
      </Td>
      <Td className="num whitespace-nowrap">{g.ports.length ? g.ports.map((p) => `COM${p}`).join(', ') : <span className="text-mute">—</span>}</Td>
      <Td right className="whitespace-nowrap text-mute @max-2xl:hidden">
        {g.lastSeen ? ago(g.lastSeen) : '—'}
      </Td>
      <Td right>
        <Badge>
          <span className={cn(!g.present && 'text-mute')}>{g.present ? t('usbcom.isConnected') : t('usbcom.isAbsent')}</span>
        </Badge>
      </Td>
    </Tr>
  )
}
