import { Power } from 'lucide-react'
import type { ReactNode } from 'react'
import { Button, Card, ErrorNote, KV, Loading, Meter, Page } from '@/components/ui'
import { useI18n } from '@/i18n'
import { gb, mem, num } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import { go } from '@/lib/nav'
import { programName } from '@/lib/ram'
import type { MemoryUse } from '@/types/ipc'

/** Beyond these, programs use so little that they only make the list longer. */
const TOP = 25

export default function MemoryPage() {
  const { t } = useI18n()
  const q = useApi('activity.memory', { top: TOP }, { every: 3000 })
  const m = q.data
  return (
    <Page
      title={t('nav.hw.memory.title')}
      subtitle={t('memory.subtitle')}
      action={
        <Button icon={Power} onClick={() => go('tools.optimizer')}>
          {t('memory.close')}
        </Button>
      }
    >
      {q.error && <ErrorNote error={q.error} onRetry={q.refresh} />}
      {!m && q.loading && <Loading text={t('memory.loading')} />}
      {m && (
        <div className="grid items-start gap-5 xl:grid-cols-[minmax(0,1fr)_360px]">
          <Programs m={m} />
          <Division m={m} />
        </div>
      )}
    </Page>
  )
}

function Programs({ m }: { m: MemoryUse }) {
  const { t } = useI18n()
  const largest = m.programs[0]?.memory ?? 0
  return (
    <Card title={t('memory.programs')}>
      <ul>
        {m.programs.map((p) => (
          <li key={p.name} className="flex h-10 items-center gap-4 border-b border-line-soft last:border-0">
            <div className="flex min-w-0 flex-1 items-baseline gap-2">
              <span className="truncate">{programName(p)}</span>
              <span className="num shrink-0 text-[12.5px] text-faint">
                {[p.system && 'Windows', p.processes > 1 && t('memory.processes', { n: p.processes })].filter(Boolean).join(' · ')}
              </span>
            </div>
            <span className="w-32 shrink-0">
              <Meter className="h-1.5" value={p.memory} max={largest} label={programName(p)} />
            </span>
            <span className="num w-20 shrink-0 text-right">{mem(p.memory)}</span>
            <span className="num w-12 shrink-0 text-right text-mute">{t('memory.share', { p: num((p.memory / m.total) * 100, 1) })}</span>
          </li>
        ))}
      </ul>
      {m.others > 0 && <p className="mt-3 text-[13px] text-mute">{t('memory.others', { n: m.others })}</p>}
    </Card>
  )
}

function Division({ m }: { m: MemoryUse }) {
  const { t } = useI18n()
  const { programs, compressed, graphics, windows, rest } = m.parts
  const parts = [
    { label: t('memory.programs'), tip: t('memory.programsTip'), bytes: programs, fill: 'bg-fill-2' },
    { label: t('memory.compressed'), tip: t('memory.compressedTip'), bytes: compressed, fill: 'bg-fill-2/75' },
    { label: t('memory.graphics'), tip: t('memory.graphicsTip'), bytes: graphics, fill: 'bg-fill-2/55' },
    { label: t('memory.windows'), tip: t('memory.windowsTip'), bytes: windows, fill: 'bg-fill-2/40' },
    { label: t('memory.rest'), tip: t('memory.restTip'), bytes: rest, fill: 'bg-fill-2/25' },
  ]
  return (
    <Card title={t('memory.division')}>
      <div className="num flex items-baseline gap-1.5 text-[30px] leading-9 font-semibold tracking-[-0.02em] whitespace-nowrap">
        {gb(m.used)} GB <span className="text-[13px] font-normal tracking-normal text-mute">{t('panel.ramOf', { total: `${gb(m.total)} GB` })}</span>
      </div>
      <div role="img" aria-label={t('panel.ramLoad', { p: num((m.used / m.total) * 100) })} className="mt-3 flex h-2.5 overflow-hidden rounded-full border border-line-soft bg-track">
        {parts.map((p) => (
          <span key={p.label} className={p.fill} style={{ width: `${((p.bytes ?? 0) / m.total) * 100}%` }} />
        ))}
      </div>
      <KV
        className="mt-4"
        rows={[
          ...parts.map(({ label, tip, bytes, fill }): [ReactNode, ReactNode] => [
            <span key={label} data-tip={tip} tabIndex={0} className="inline-flex items-center gap-2">
              <span className={`size-2 rounded-[3px] ${fill}`} />
              {label}
            </span>,
            bytes === null ? null : mem(bytes),
          ]),
          [t('memory.available'), `${gb(m.total - m.used)} GB`],
          [
            <span key="committed" data-tip={t('memory.committedTip')} tabIndex={0}>
              {t('memory.committed')}
            </span>,
            m.committed === null ? null : mem(m.committed),
          ],
        ]}
      />
    </Card>
  )
}
