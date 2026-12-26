import { Laptop, MonitorSmartphone, Play, Router, Square } from 'lucide-react'
import { useMemo, useState } from 'react'
import { Badge, Button, Card, cn, Empty, Meter, Note, Page, Resolve, SearchInput, Table, Td, Th, Tr, useGrowing } from '@/components/ui'
import { useI18n } from '@/i18n'
import { fold } from '@/lib/format'
import { useJob } from '@/lib/job'
import type { ScanStatus } from '@/types/ipc'

const ROLE = {
  this: { icon: Laptop, label: 'lan.thisPc' },
  router: { icon: Router, label: 'lan.router' },
  device: { icon: MonitorSmartphone, label: null },
} as const

export default function Lan() {
  const { t } = useI18n()
  const job = useJob('network.scanStatus', 'network.scanStart', 'network.scanStop', 400)
  return (
    <Page
      title={t('lan.title')}
      subtitle={t('lan.subtitle')}
      action={
        job.running ? (
          <Button icon={Square} onClick={() => void job.stop()}>
            {t('common.stop')}
          </Button>
        ) : (
          <Button variant="primary" icon={Play} busy={job.busy} onClick={() => void job.start()}>
            {job.data?.hosts.length ? t('lan.again') : t('lan.start')}
          </Button>
        )
      }
    >
      <Resolve q={job}>{(d) => <View d={d} />}</Resolve>
    </Page>
  )
}

function View({ d }: { d: ScanStatus }) {
  const { t } = useI18n()
  const [text, setText] = useState('')
  const rows = useMemo(() => {
    const f = fold(text)
    return d.hosts.filter((h) => !f || fold(`${h.ip} ${h.name ?? ''} ${h.mac ?? ''}`).includes(f))
  }, [d.hosts, text])
  const [most, end] = useGrowing(rows.length)
  if (!d.running && !d.hosts.length) {
    return (
      <Card>
        <Empty icon={MonitorSmartphone} title={d.error ?? t('lan.none')}>
          {t('lan.noneHint')}
        </Empty>
      </Card>
    )
  }
  return (
    <>
      {d.running && (
        <Card title={d.range ? t('lan.searchingIn', { range: d.range }) : t('lan.searching')}>
          <Meter value={d.progress * 100} label={t('lan.progress')} />
        </Card>
      )}
      {d.error && <Note tone="warn">{d.error}</Note>}
      <Card
        title={t('lan.found', { n: d.hosts.length })}
        subtitle={d.running ? undefined : t('lan.network', { range: d.range ?? '' })}
        action={<SearchInput value={text} onChange={setText} placeholder={t('lan.filter')} className="w-52" />}
      >
        <Table end={end}>
          <thead>
            <tr>
              <Th>{t('lan.device')}</Th>
              <Th>{t('lan.ip')}</Th>
              <Th>{t('lan.mac')}</Th>
              <Th />
            </tr>
          </thead>
          <tbody>
            {rows.slice(0, most).map((h) => {
              const r = ROLE[h.role]
              return (
                <Tr key={h.ip}>
                  <Td className="w-full max-w-0">
                    <span className="flex items-center gap-3">
                      <r.icon size={16} strokeWidth={1.6} className="shrink-0 text-mute" aria-hidden />
                      <span className={cn('min-w-0 truncate', h.name ? 'selectable font-medium' : 'text-mute')}>{h.name ?? t('lan.noName')}</span>
                    </span>
                  </Td>
                  <Td className="num selectable whitespace-nowrap">{h.ip}</Td>
                  <Td className="num selectable whitespace-nowrap">
                    {h.mac ?? <span className="text-mute">{t('common.notReported')}</span>}
                    {h.random && (
                      <span className="ml-2 text-[12px] text-mute" data-tip={t('lan.randomTip')}>
                        {t('lan.random')}
                      </span>
                    )}
                  </Td>
                  <Td right>{r.label && <Badge>{t(r.label)}</Badge>}</Td>
                </Tr>
              )
            })}
          </tbody>
        </Table>
        {!d.running && <p className="mt-3 text-[13px] text-mute">{t('lan.unknownHint')}</p>}
      </Card>
    </>
  )
}
