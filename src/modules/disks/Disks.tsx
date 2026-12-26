import { RefreshCw } from 'lucide-react'
import { useState } from 'react'
import { Badge, Button, Card, Donut, Empty, KV, Meter, Note, Page, Resolve, SensorText, Table, Td, Term, Th, Tr, cn, sensorReason, toneFor, type BadgeTone } from '@/components/ui'
import { useI18n, type PlainKey } from '@/i18n'
import { diskSize, num, pct, size, temp } from '@/lib/format'
import { useApi, api } from '@/lib/ipc'
import { busLabel } from '@/modules/system/System'
import type { Disks as DiskData, Health, SensorValue } from '@/types/ipc'

export const HEALTH: Record<Health, { label: PlainKey; tone: BadgeTone }> = {
  healthy: { label: 'disks.healthy', tone: 'ok' },
  warning: { label: 'disks.warning', tone: 'warn' },
  critical: { label: 'disks.critical', tone: 'crit' },
  unknown: { label: 'disks.unknown', tone: 'neutral' },
}

export default function Disks() {
  const { t, rich } = useI18n()
  const q = useApi('disks.list', undefined, { every: 30_000 })
  const [busy, setBusy] = useState(false)
  const again = async () => {
    setBusy(true)
    await api('disks.list', { force: true }).catch(() => undefined)
    await q.refresh()
    setBusy(false)
  }
  return (
    <Page
      title={t('nav.hw.disks.title')}
      subtitle={rich('disks.subtitle', { smart: <Term k="S.M.A.R.T." /> })}
      action={
        <Button icon={RefreshCw} busy={busy} onClick={() => void again()}>
          {t('disks.again')}
        </Button>
      }
    >
      <Resolve q={q} loading={t('disks.loading')}>
        {(d) =>
          d.disks.length === 0 ? (
            <Empty title={t('disks.none')} />
          ) : (
            <>
              {d.disks.map((x) => (
                <DiskCard key={x.disk.index} d={x} volumes={d.volumes} />
              ))}
            </>
          )
        }
      </Resolve>
    </Page>
  )
}

const tb = (b: number) => (b >= 1e12 ? `${num(b / 1e12, b < 1e13 ? 1 : 0)} TB` : `${num(b / 1e9)} GB`)

function DiskCard({ d, volumes }: { d: DiskData['disks'][number]; volumes: DiskData['volumes'] }) {
  const { t, rich } = useI18n()
  const { disk, smart: s } = d
  const [attrs, setAttrs] = useState(false)
  const h = HEALTH[s.status]
  const life = s.lifePct.state === 'available' ? s.lifePct.value : null
  const mine = volumes.filter((v) => v.disk === disk.index && v.total > 0)
  const row = (label: React.ReactNode, v: SensorValue, f: (n: number) => string): [React.ReactNode, React.ReactNode] => [label, <SensorText key="v" value={v} format={f} />]
  return (
    <Card
      title={disk.model}
      subtitle={`${busLabel(disk)} · ${diskSize(disk.size)}${disk.system ? t('disks.windows') : ''}`}
      action={<Badge tone={h.tone}>{t(h.label)}</Badge>}
    >
      <div className="grid gap-x-10 gap-y-5 lg:grid-cols-[auto_1fr_1fr]">
        <Donut
          value={life}
          size={124}
          tone={s.status === 'critical' ? 'crit' : s.status === 'warning' ? 'warn' : life === null ? 'neutral' : 'ok'}
          label={life === null ? t('disks.noLife') : t('disks.lifeLabel', { p: num(life) })}
        >
          {life === null ? (
            <span className="px-4 text-[12px] text-mute">{t('disks.noLife')}</span>
          ) : (
            <>
              <span className="num text-[26px] font-semibold">{num(life)}%</span>
              <span className="text-[12px] text-mute">{t('disks.life')}</span>
            </>
          )}
        </Donut>
        <KV
          rows={[
            row(t('sensors.temperature'), s.temp, temp),
            row(
              <>
                {rich('disks.written', { tbw: <Term k="TBW" /> })}
              </>,
              s.written,
              tb,
            ),
            row(t('disks.read'), s.read, tb),
            row(t('disks.hours'), s.hours, (v) => (v < 24 ? `${num(v)} h` : t('disks.hoursValue', { h: num(v), d: Math.round(v / 24) }))),
          ]}
        />
        <KV
          rows={[
            row(t('disks.cycles'), s.cycles, (v) => num(v)),
            row(t('disks.unsafe'), s.unsafeShutdowns, (v) => num(v)),
            row(disk.media === 'hdd' ? t('disks.badSectors') : t('disks.mediaErrors'), s.errors, (v) => num(v)),
            row(t('disks.spare'), s.sparePct, (v) => pct(v)),
          ]}
        />
      </div>

      {disk.asleep && (
        <div className="mt-4">
          <Note>{[t('disks.asleep'), s.status !== 'unknown' && t('disks.asleepNumbers')].filter(Boolean).join(' ')}</Note>
        </div>
      )}
      {s.reasons.length > 0 && (
        <div className="mt-4 flex flex-col gap-2">
          {s.reasons.map((r) => (
            <Note key={r} tone={s.status === 'critical' ? 'crit' : s.status === 'warning' ? 'warn' : 'neutral'}>
              {r}
            </Note>
          ))}
        </div>
      )}
      {s.status === 'unknown' && s.reasons.length === 0 && !disk.asleep && (
        <div className="mt-4">
          <Note>{sensorReason(s.lifePct)}</Note>
        </div>
      )}

      {mine.length > 0 && (
        <div className="mt-5 grid gap-4 md:grid-cols-2">
          {mine.map((v) => {
            const used = ((v.total - v.free) / v.total) * 100
            return (
              <div key={v.letter}>
                <div className="num mb-1.5 flex justify-between text-[13px]">
                  <span>
                    {v.letter} {v.label && <span className="text-mute">{v.label}</span>}
                  </span>
                  <span className="text-mute">
                    {t('disks.freeOf', { free: size(v.free), total: size(v.total) })}
                  </span>
                </div>
                <Meter value={used} tone={toneFor(used, 90, 97)} label={t('disks.usedOf', { drive: v.letter })} />
              </div>
            )
          })}
        </div>
      )}

      <div className="num mt-4 flex flex-wrap items-center gap-x-5 gap-y-1 text-[12.5px] text-mute">
        {disk.firmware && <span className="selectable">Firmware {disk.firmware}</span>}
        {disk.serial && <span className="selectable">{t('disks.serial', { id: disk.serial })}</span>}
        {s.source && <span>{t('disks.source', { name: s.source })}</span>}
        {s.attrs.length > 0 && (
          <Button variant="ghost" size="sm" className="flush-right -my-1 ml-auto" aria-expanded={attrs} onClick={() => setAttrs((v) => !v)}>
            {attrs ? t('disks.hideAttrs') : t('disks.showAttrs', { n: s.attrs.length })}
          </Button>
        )}
      </div>
      {attrs && (
        <Table className="mt-3">
          <thead>
            <tr>
              <Th>ID</Th>
              <Th>{t('disks.attribute')}</Th>
              <Th right>{t('common.current')}</Th>
              <Th right>{t('disks.worst')}</Th>
              <Th right>{t('disks.threshold')}</Th>
              <Th right>{t('disks.raw')}</Th>
            </tr>
          </thead>
          <tbody>
            {s.attrs.map((a) => {
              const bad = a.threshold > 0 && a.current <= a.threshold
              return (
                <Tr key={a.id}>
                  <Td className="num text-mute">{a.id.toString(16).padStart(2, '0').toUpperCase()}</Td>
                  <Td className={cn(bad && 'text-crit')}>{a.name}</Td>
                  <Td right>{a.current}</Td>
                  <Td right>{a.worst}</Td>
                  <Td right className="text-mute">
                    {a.threshold}
                  </Td>
                  <Td right>{num(a.raw)}</Td>
                </Tr>
              )
            })}
          </tbody>
        </Table>
      )}
    </Card>
  )
}
