import { useMemo, useState } from 'react'
import { Badge, Card, Empty, Note, Page, Resolve, SearchInput, Segmented, Table, Td, Term, Th, Tr } from '@/components/ui'
import { useI18n } from '@/i18n'
import { byName, fold, num } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import type { LinkState, PciDevice, PcieLink, UsbDevice } from '@/types/ipc'

export const linkText = (l: PcieLink) => `${l.gen}.0 x${l.width}`
const usbSpeed = (m: number) => (m >= 1000 ? `${num(m / 1000, 1, 0)} Gb/s` : `${num(m, 1, 0)} Mb/s`)

export default function Buses() {
  const { t } = useI18n()
  const q = useApi('system.buses', undefined, { every: 15_000 })
  const [bus, setBus] = useState<'pcie' | 'usb'>('pcie')
  const [find, setFind] = useState('')
  return (
    <Page
      title={t('buses.title')}
      subtitle={t('buses.subtitle')}
      action={
        <>
          <SearchInput value={find} onChange={setFind} placeholder={t('buses.filter')} className="w-56" />
          <Segmented
            label={t('gpu.bus')}
            options={[
              { value: 'pcie', label: `PCIe${q.data ? ` · ${q.data.pcie.length}` : ''}` },
              { value: 'usb', label: `USB${q.data ? ` · ${q.data.usb.filter((u) => !u.isHub).length}` : ''}` },
            ]}
            value={bus}
            onChange={setBus}
          />
        </>
      }
    >
      <Resolve q={q} loading={t('buses.loading')}>
        {(d) => (bus === 'pcie' ? <Pcie list={d.pcie} find={find} /> : <Usb list={d.usb} find={find} />)}
      </Resolve>
    </Page>
  )
}

function Pcie({ list, find }: { list: PciDevice[]; find: string }) {
  const { t } = useI18n()
  const shown = useMemo(() => {
    const f = fold(find)
    return list
      .filter((d) => fold(`${d.name} ${d.class}`).includes(f))
      .sort((a, b) => Number(b.state === 'narrow') - Number(a.state === 'narrow') || b.link.maxWidth - a.link.maxWidth || byName(a.name, b.name))
  }, [list, find])
  const narrow = list.filter((d) => d.state === 'narrow')
  return (
    <>
      {narrow.length > 0 && (
        <Note tone="warn">
          {t('buses.narrow', { n: narrow.length })}
        </Note>
      )}
      <Card>
        {shown.length === 0 ? (
          <Empty title={t('buses.none')} />
        ) : (
          <Table>
            <thead>
              <tr>
                <Th>{t('common.device')}</Th>
                <Th>{t('common.type')}</Th>
                <Th>
                  <Term k="PCIe">{t('common.current')}</Term>
                </Th>
                <Th>{t('common.maximum')}</Th>
                <Th>{t('common.status')}</Th>
              </tr>
            </thead>
            <tbody>
              {shown.map((d) => (
                <Tr key={d.instanceId}>
                  <Td grow sub={d.location}>
                    {d.name}
                  </Td>
                  <Td className="whitespace-nowrap text-mute">{d.class}</Td>
                  <Td className="num whitespace-nowrap">{linkText(d.link)}</Td>
                  <Td className="num whitespace-nowrap text-mute">
                    {d.link.maxGen}.0 x{d.link.maxWidth}
                  </Td>
                  <Td className="whitespace-nowrap">
                    <PcieState state={d.state} />
                  </Td>
                </Tr>
              ))}
            </tbody>
          </Table>
        )}
      </Card>
    </>
  )
}

function PcieState({ state }: { state: LinkState }) {
  const { t } = useI18n()
  switch (state) {
    case 'narrow':
      return <Badge tone="warn">{t('buses.fewerLanes')}</Badge>
    case 'laptop':
      return <Badge tip={t('buses.laptopTip')}>{t('buses.laptop')}</Badge>
    case 'saving':
      return <Badge tip={t('buses.powerSavingTip')}>{t('buses.powerSaving')}</Badge>
    default:
      return <span className="text-mute">{t(({ max: 'buses.atMax', shared: 'buses.shared', port: 'buses.port' } as const)[state])}</span>
  }
}

function Usb({ list, find }: { list: UsbDevice[]; find: string }) {
  const { t } = useI18n()
  const [hubs, setHubs] = useState(false)
  const shown = useMemo(() => {
    const f = fold(find)
    return list
      .filter((d) => (hubs || !d.isHub) && fold(`${d.name} ${d.class} ${d.hub}`).includes(f))
      .sort((a, b) => Number(b.belowCapability) - Number(a.belowCapability) || (b.speedMbps ?? 0) - (a.speedMbps ?? 0) || byName(a.name, b.name))
  }, [list, find, hubs])
  const slow = list.filter((d) => d.belowCapability)
  return (
    <>
      {slow.length > 0 && (
        <Note tone="warn">
          {t('buses.slow', { n: slow.length })}
        </Note>
      )}
      <Card
        action={
          <Segmented
            label={t('buses.showHubs')}
            options={[
              { value: 0, label: t('buses.devices') },
              { value: 1, label: t('buses.withHubs') },
            ]}
            value={hubs ? 1 : 0}
            onChange={(v) => setHubs(v === 1)}
          />
        }
      >
        {shown.length === 0 ? (
          <Empty title={t('buses.noUsb')} />
        ) : (
          <Table>
            <thead>
              <tr>
                <Th>{t('common.device')}</Th>
                <Th>{t('common.type')}</Th>
                <Th>{t('common.port')}</Th>
                <Th>{t('buses.id')}</Th>
                <Th right>{t('common.speed')}</Th>
                <Th>{t('common.status')}</Th>
              </tr>
            </thead>
            <tbody>
              {shown.map((d) => (
                <Tr key={`${d.hub}${d.port}${d.instanceId}`}>
                  <Td grow className="font-medium">
                    {d.name}
                  </Td>
                  <Td className="whitespace-nowrap text-mute">{d.class}</Td>
                  <Td className="num text-mute" data-tip={d.hub}>
                    {d.port}
                  </Td>
                  <Td className="selectable num text-mute">
                    {d.vid.toString(16).padStart(4, '0').toUpperCase()}:{d.pid.toString(16).padStart(4, '0').toUpperCase()}
                  </Td>
                  <Td right>
                    {d.speedMbps === null ? '—' : usbSpeed(d.speedMbps)}
                    <div className="text-[12px] text-mute">USB {d.version}</div>
                  </Td>
                  <Td className="whitespace-nowrap">{d.belowCapability ? <Badge tone="warn">{t('buses.below')}</Badge> : <span className="text-mute">{t('buses.normal')}</span>}</Td>
                </Tr>
              ))}
            </tbody>
          </Table>
        )}
      </Card>
    </>
  )
}
