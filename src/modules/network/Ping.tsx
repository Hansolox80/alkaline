import { Pencil, Plus, RotateCcw, Trash2 } from 'lucide-react'
import { useMemo, useState } from 'react'
import { Badge, Button, Card, Empty, IconButton, LineChart, Modal, Page, Resolve, TextInput, type ChartSeries } from '@/components/ui'
import { useI18n } from '@/i18n'
import { setConfig, useConfig } from '@/lib/app'
import { useApi } from '@/lib/ipc'
import type { PingLine, PingTarget } from '@/types/ipc'
import { jitterTone, loss, lossTone, ms, pingTone, toneText } from './shared'

const MAX = 6

export default function Ping() {
  const { t } = useI18n()
  const q = useApi('network.ping', undefined, { every: 1000 })
  const [editing, setEditing] = useState(false)
  return (
    <Page
      title={t('ping.title')}
      subtitle={t('ping.subtitle')}
      action={
        <Button icon={Pencil} onClick={() => setEditing(true)}>
          {t('ping.edit')}
        </Button>
      }
    >
      <Resolve q={q} loading={t('ping.loading')}>
        {(lines) =>
          lines.length ? (
            <div className="grid gap-5 xl:grid-cols-2">
              {lines.map((l) => (
                <Line key={`${l.name}|${l.host}`} l={l} />
              ))}
            </div>
          ) : (
            <Card>
              <Empty title={t('ping.none')} action={<Button onClick={() => setEditing(true)}>{t('ping.add')}</Button>} />
            </Card>
          )
        }
      </Resolve>
      {editing && <Editor onClose={() => setEditing(false)} />}
    </Page>
  )
}

function Line({ l }: { l: PingLine }) {
  const { t } = useI18n()
  const series = useMemo<ChartSeries[]>(() => [{ id: 'ms', label: 'Ping', values: l.ms, area: true }], [l.ms])
  const s = l.stats
  return (
    <Card
      title={l.name}
      subtitle={<span className="selectable block truncate">{l.ip && l.ip !== l.host ? `${l.host} · ${l.ip}` : l.host}</span>}
      action={
        <>
          {l.tcp && <Badge tip={t('ping.tcpTip')}>{t('ping.viaTcp')}</Badge>}
          <span className={`num text-[26px] leading-8 font-semibold tracking-[-0.01em] ${toneText[pingTone(l.now)] ?? ''}`}>{ms(l.now)}</span>
        </>
      }
    >
      {l.error ? (
        <p className="py-6 text-center text-[13px] text-mute">{l.error}</p>
      ) : (
        <>
          <LineChart times={l.ts} series={series} label={t('ping.chart', { name: l.name })} height={130} unit="ms" min={0} windowMs={300_000} maxGap={1600} />
          <dl className="num mt-4 grid grid-cols-5 gap-3 text-[13px]">
            <Item label={t('common.average')} value={ms(s.avg)} />
            <Item label={t('ping.min')} value={ms(s.min)} />
            <Item label={t('common.maximum')} value={ms(s.max)} />
            <Item label="Jitter" value={ms(s.jitter)} cls={s.sent < 10 ? undefined : toneText[jitterTone(s.jitter)]} />
            <Item label={t('ping.loss')} value={loss(s)} cls={toneText[lossTone(s)]} />
          </dl>
        </>
      )}
    </Card>
  )
}

function Item({ label, value, cls }: { label: string; value: string; cls?: string | undefined }) {
  return (
    <div>
      <dt className="text-mute">{label}</dt>
      <dd className={`font-medium ${cls ?? ''}`}>{value}</dd>
    </div>
  )
}

function Editor({ onClose }: { onClose: () => void }) {
  const { t } = useI18n()
  const cfg = useConfig()
  const [rows, setRows] = useState<PingTarget[]>(cfg?.pingTargets ?? [])
  const patch = (i: number, p: Partial<PingTarget>) => setRows((r) => r.map((x, j) => (j === i ? { ...x, ...p } : x)))
  const clean = rows.map((r) => ({ name: r.name.trim() || r.host.trim(), host: r.host.trim() })).filter((r) => r.host)
  const bad = clean.find((r) => !/^[a-z0-9.-]+$/i.test(r.host))
  /** An empty list makes the backend go back to the default servers. */
  const save = async (pingTargets: PingTarget[]) => {
    await setConfig({ pingTargets })
    onClose()
  }
  return (
    <Modal
      title={t('ping.servers')}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" icon={RotateCcw} className="mr-auto" onClick={() => void save([])}>
            {t('ping.defaults')}
          </Button>
          <Button onClick={onClose}>{t('common.cancel')}</Button>
          <Button variant="primary" disabled={Boolean(bad) || clean.length === 0} onClick={() => void save(clean)}>
            {t('common.save')}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-2">
        {rows.map((r, i) => (
          <div key={i} className="grid grid-cols-[minmax(0,1fr)_minmax(0,1.6fr)_auto] items-center gap-2">
            <TextInput aria-label={t('common.name')} placeholder={t('common.name')} value={r.name} maxLength={40} onChange={(e) => patch(i, { name: e.target.value })} />
            <TextInput aria-label={t('lag.address')} placeholder={t('ping.addressPlaceholder')} value={r.host} maxLength={253} onChange={(e) => patch(i, { host: e.target.value })} />
            <IconButton size="md" icon={Trash2} label={t('fans.removePoint')} onClick={() => setRows((x) => x.filter((_, j) => j !== i))} />
          </div>
        ))}
      </div>
      {bad && <p className="mt-2 text-[13px] text-warn">{t('ping.invalid', { host: bad.host })}</p>}
      <Button size="sm" variant="ghost" icon={Plus} className="mt-3" disabled={rows.length >= MAX} onClick={() => setRows((x) => [...x, { name: '', host: '' }])}>
        {t('ping.add')}
      </Button>
    </Modal>
  )
}
