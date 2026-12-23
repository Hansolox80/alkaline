import { ArrowUpRight, Check, CircuitBoard, Copy, Gpu, RefreshCw, Settings2, TriangleAlert } from 'lucide-react'
import { useEffect, useState, type ReactNode } from 'react'
import { Badge, Button, Card, cn, Empty, IconButton, KV, Meter, Note, Page, Resolve, SearchInput, Table, Td, Th, Toggle, Tr } from '@/components/ui'
import { useI18n } from '@/i18n'
import { copy } from '@/lib/copy'
import { openExternal } from '@/lib/app'
import { ago, driverDate, fold, isoDate, size } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import { useJob } from '@/lib/job'
import { persisted, useStore } from '@/lib/store'
import type { BoardDriver, DeviceProblem, DriverOffer, DriverPackage, DriversInfo, GpuDriver, LatestDriver, OfficialLink } from '@/types/ipc'

const prefs = persisted('alkaline.drivers', { online: false })

export default function Drivers() {
  const { t } = useI18n()
  const q = useApi('drivers.info')
  const job = useJob('drivers.status', 'drivers.check', 'drivers.stop', 400)
  const { online } = useStore(prefs)
  const [reading, setReading] = useState(false)
  const { refresh } = q
  // When the check ends, the page is read again with the result.
  const { running } = job
  useEffect(() => {
    if (!running) void refresh()
  }, [running, refresh])
  const verify = async () => {
    setReading(true)
    await (online ? job.start() : refresh())
    setReading(false)
  }
  return (
    <Page
      title={t('drivers.title')}
      subtitle={t('drivers.subtitle')}
      action={
        <Button variant="primary" icon={RefreshCw} busy={reading || running} onClick={() => void verify()}>
          {t('drivers.checkAll')}
        </Button>
      }
    >
      <Card>
        <div className="flex flex-wrap items-center gap-x-6 gap-y-3">
          <label className="flex min-w-0 flex-1 basis-96 items-center gap-3">
            <Toggle label={t('drivers.online')} checked={online} disabled={running} onChange={(v) => prefs.set({ online: v })} />
            <span>
              <span className="block text-[13px] font-medium">{t('drivers.online')}</span>
              <span className="block text-[12.5px] text-mute">{t('drivers.onlineHint')}</span>
            </span>
          </label>
          {running ? (
            <div className="flex w-72 items-center gap-3">
              <div className="min-w-0 flex-1">
                <p className="mb-1.5 truncate text-[12.5px] text-mute">{job.data?.step ?? t('drivers.starting')}</p>
                <Meter label={t('common.progress')} value={job.data?.percent ?? 0} max={100} />
              </div>
              <Button size="sm" onClick={() => void job.stop()}>
                {t('common.cancel')}
              </Button>
            </div>
          ) : (
            <span className="text-[12.5px] text-mute">{q.data?.checkedAt ? t('drivers.lastCheck', { when: ago(q.data.checkedAt) }) : t('drivers.neverChecked')}</span>
          )}
        </div>
      </Card>
      <Resolve q={q} loading={t('drivers.loading')}>
        {(d) => <Content d={d} />}
      </Resolve>
    </Page>
  )
}

function Content({ d }: { d: DriversInfo }) {
  const { t } = useI18n()
  const failing = d.problems.filter((p) => !p.disabled)
  const disabled = d.problems.filter((p) => p.disabled)
  return (
    <>
      <div className="grid items-start gap-5 xl:grid-cols-2">
        <Card title={t('nav.hw.gpu.title')}>
          {d.gpus.length === 0 ? (
            <Empty icon={Gpu} title={t('gpu.none')} />
          ) : (
            <div className="divide-y divide-line-soft">
              {d.gpus.map((g) => (
                <GpuRow key={g.id} g={g} />
              ))}
            </div>
          )}
        </Card>
        <BoardCard b={d.board} />
      </div>
      <Card
        title={t('drivers.problems')}
        subtitle={t('drivers.problemsHint')}
        action={
          <div className="flex gap-2">
            <Button size="sm" icon={Settings2} onClick={() => void openExternal('devmgmt.msc')}>
              {t('drivers.deviceManager')}
            </Button>
            <Button size="sm" onClick={() => void openExternal('ms-settings:windowsupdate-optionalupdates')}>
              {t('drivers.optional')}
            </Button>
          </div>
        }
      >
        {failing.length === 0 ? (
          <p className="flex items-center gap-2 text-[13px]">
            <Check size={16} className="text-ok-2" aria-hidden />
            {t('drivers.allWorking')}
          </p>
        ) : (
          <div className="divide-y divide-line-soft">
            {failing.map((p) => (
              <ProblemRow key={p.id} p={p} />
            ))}
          </div>
        )}
        {disabled.length > 0 && (
          <p className="mt-4 text-[12.5px] text-mute">
            {t('drivers.disabled', { n: disabled.length, list: disabled.map((p) => p.name).join(', ') })}
          </p>
        )}
      </Card>
      {(d.offers || d.offersError) && <Offers list={d.offers} error={d.offersError} />}
      <Packages list={d.packages} />
    </>
  )
}

/** Status relative to the last check. */
function State({ newer, latest, basic }: { newer: boolean | null; latest: LatestDriver | null; basic?: boolean }) {
  const { t } = useI18n()
  if (basic) return <Badge tone="crit">{t('drivers.noVendor')}</Badge>
  if (newer) return <Badge tone="warn">{t('drivers.newVersion')}</Badge>
  if (newer === false) return <Badge tone="ok">{t('drivers.upToDate')}</Badge>
  return latest ? null : <Badge tip={t('drivers.notCheckedTip')}>{t('drivers.notChecked')}</Badge>
}

const published = (l: LatestDriver) => [l.version, l.date && isoDate(l.date), l.size].filter(Boolean).join(' · ')

function Open({ link, primary, children }: { link: OfficialLink; primary?: boolean; children?: ReactNode }) {
  return (
    <Button size="sm" variant={primary ? 'primary' : 'secondary'} icon={ArrowUpRight} onClick={() => void openExternal(link.url)}>
      {children ?? link.label}
    </Button>
  )
}

function GpuRow({ g }: { g: GpuDriver }) {
  const { t } = useI18n()
  const update = (g.newer || g.basic) && g.latest
  return (
    <div className="py-4 first:pt-0 last:pb-0">
      <div className="mb-2.5 flex items-start justify-between gap-3">
        <p className="min-w-0 text-[13px] font-medium">{g.name}</p>
        <State newer={g.newer} latest={g.latest} basic={g.basic} />
      </div>
      <KV
        rows={[
          [t('drivers.installed'), g.basic ? t('drivers.basic') : [g.version, g.dateMs && driverDate(g.dateMs)].filter(Boolean).join(' · ') || null],
          ...(g.latest ? [[t('drivers.latest'), published(g.latest)] as [string, string]] : []),
        ]}
      />
      {g.note && <p className="mt-2 text-[12.5px] text-mute">{g.note}</p>}
      <div className="mt-3 flex gap-2">
        {update ? <Open link={{ label: t('drivers.download', { v: update.version }), url: update.url }} primary /> : <Open link={g.link} />}
      </div>
    </div>
  )
}

function BoardCard({ b }: { b: BoardDriver }) {
  const { t } = useI18n()
  const tag = b.serviceTag
  return (
    <Card title={b.notebook ? t('drivers.laptopBios') : t('drivers.boardBios')} action={b.latest || b.newer !== null ? <State newer={b.newer} latest={b.latest} /> : undefined}>
      {b.model || b.version ? (
        <KV
          rows={[
            [t('common.model'), b.model && b.maker && !b.model.startsWith(b.maker) ? `${b.maker} ${b.model}` : (b.model ?? b.maker)],
            [t('drivers.biosInstalled'), [b.version, b.date && isoDate(b.date)].filter(Boolean).join(' · ') || null],
            ...(b.latest ? [[t('drivers.biosLatest'), published(b.latest)] as [string, string]] : []),
            ...(tag
              ? [
                  [
                    t('drivers.serviceTag'),
                    <span key="tag" className="inline-flex items-center gap-1">
                      {tag}
                      <IconButton
                        icon={Copy}
                        label={t('drivers.copyTag')}
                        onClick={() => void copy(tag, t('drivers.tagCopied'))}
                      />
                    </span>,
                  ] as [string, ReactNode],
                ]
              : []),
          ]}
        />
      ) : (
        <Empty icon={CircuitBoard} title={t('drivers.noBoard')} />
      )}
      {b.note && <p className="mt-2 text-[12.5px] text-mute">{b.note}</p>}
      <p className="mt-3 text-[12.5px] text-mute">
        {t('drivers.biosCare', { dell: tag ? t('drivers.dellTag') : '' })}
      </p>
      <div className="mt-3 flex flex-wrap gap-2">
        {b.links.map((l) => (
          <Open key={l.url} link={l} />
        ))}
      </div>
    </Card>
  )
}

function ProblemRow({ p }: { p: DeviceProblem }) {
  const { t } = useI18n()
  const id = p.hardwareId
  return (
    <div className="flex flex-wrap items-start gap-x-4 gap-y-3 py-4 first:pt-0 last:pb-0">
      <TriangleAlert size={17} className="mt-0.5 shrink-0 text-warn" aria-hidden />
      <div className="min-w-0 flex-1 basis-80">
        <p className="text-[13px] font-medium">
          {p.name}
          <span className="ml-2 font-normal text-mute">{[p.kind, p.maker].filter(Boolean).join(' · ')}</span>
        </p>
        <p className="mt-0.5 text-[13px]">
          {p.what} <span className="text-mute">{t('drivers.code', { n: p.code })}</span>
        </p>
        <p className="mt-0.5 text-[12.5px] text-mute">{p.fix}</p>
      </div>
      <div className="flex gap-2">
        {id && (
          <Button
            size="sm"
            icon={Copy}
            tip={id}
            onClick={() => void copy(id, t('drivers.codeCopied'))}
          >
            {t('drivers.copyCode')}
          </Button>
        )}
        {p.link && <Open link={p.link} />}
      </div>
    </div>
  )
}

function Offers({ list, error }: { list: DriverOffer[] | null; error: string | null }) {
  const { t } = useI18n()
  return (
    <Card
      title={t('drivers.fromWu')}
      subtitle={t('drivers.fromWuHint')}
      action={
        list?.length ? (
          <Button size="sm" variant="primary" onClick={() => void openExternal('ms-settings:windowsupdate-optionalupdates')}>
            {t('drivers.installWu')}
          </Button>
        ) : undefined
      }
    >
      {error && <Note tone="warn">{error}</Note>}
      {list?.length === 0 && (
        <p className="flex items-center gap-2 text-[13px]">
          <Check size={16} className="text-ok-2" aria-hidden />
          {t('drivers.noneNew')}
        </p>
      )}
      {!!list?.length && (
        <Table>
          <thead>
            <tr>
              <Th>{t('drivers.driver')}</Th>
              <Th>{t('common.type')}</Th>
              <Th>{t('common.version')}</Th>
              <Th right>{t('common.date')}</Th>
              <Th right>{t('common.size')}</Th>
            </tr>
          </thead>
          <tbody>
            {list.map((o, i) => (
              <Tr key={i}>
                <Td>
                  <p className="font-medium">{o.name}</p>
                  <p className="text-[12px] text-mute">{o.provider}</p>
                </Td>
                <Td>{o.kind}</Td>
                <Td className="num">{o.version ?? '—'}</Td>
                <Td right className="num">
                  {o.dateMs ? driverDate(o.dateMs) : '—'}
                </Td>
                <Td right className="num">
                  {o.bytes ? size(o.bytes) : '—'}
                </Td>
              </Tr>
            ))}
          </tbody>
        </Table>
      )}
    </Card>
  )
}

function Packages({ list }: { list: DriverPackage[] }) {
  const { t } = useI18n()
  const [text, setText] = useState('')
  const want = fold(text)
  const rows = list.filter((p) => !want || fold(`${p.name} ${p.kind} ${p.provider}`).includes(want))
  return (
    <Card
      title={t('drivers.others')}
      subtitle={t('drivers.othersHint')}
      action={list.length > 8 ? <SearchInput className="w-60" value={text} onChange={setText} placeholder={t('drivers.search')} /> : undefined}
    >
      {rows.length === 0 ? (
        <Empty title={text ? t('drivers.noMatch') : t('drivers.noOthers')}>{!text && t('drivers.onlyWindows')}</Empty>
      ) : (
        <Table className={cn(rows.length > 12 && 'max-h-[460px]')}>
          <thead>
            <tr>
              <Th>{t('common.device')}</Th>
              <Th>{t('common.type')}</Th>
              <Th>{t('common.version')}</Th>
              <Th right>{t('common.date')}</Th>
              <Th right>{t('drivers.page')}</Th>
            </tr>
          </thead>
          <tbody>
            {rows.map((p, i) => (
              <Tr key={i}>
                <Td>
                  <p className="font-medium">{p.name}</p>
                  <p className="text-[12px] text-mute">
                    {p.provider}
                    {p.devices > 1 && t('drivers.serves', { n: p.devices })}
                  </p>
                </Td>
                <Td>{p.kind}</Td>
                <Td className="num">{p.version ?? '—'}</Td>
                <Td right className="num">
                  {p.dateMs ? driverDate(p.dateMs) : '—'}
                </Td>
                <Td right>{p.link ? <IconButton icon={ArrowUpRight} label={`${p.link.label}: ${p.name}`} onClick={() => void openExternal(p.link!.url)} /> : null}</Td>
              </Tr>
            ))}
          </tbody>
        </Table>
      )}
    </Card>
  )
}
