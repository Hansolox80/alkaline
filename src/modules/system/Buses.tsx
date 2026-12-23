import { useMemo, useState } from 'react'
import { Badge, Card, Empty, Note, Page, Resolve, SearchInput, Segmented, Table, Td, Term, Th, Tr } from '@/components/ui'
import { fold, num, plural } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import type { PciDevice, PcieLink, UsbDevice } from '@/types/ipc'

export const linkText = (l: PcieLink) => `${l.gen}.0 x${l.width}`
const usbSpeed = (m: number) => (m >= 1000 ? `${num(m / 1000, 1, 0)} Gb/s` : `${num(m, 1, 0)} Mb/s`)

export default function Buses() {
  const q = useApi('system.buses', undefined, { every: 15_000 })
  const [bus, setBus] = useState<'pcie' | 'usb'>('pcie')
  const [find, setFind] = useState('')
  return (
    <Page
      title="PCIe e USB"
      subtitle="A velocidade que cada dispositivo negociou de fato, comparada ao que ele suporta"
      action={
        <>
          <SearchInput value={find} onChange={setFind} placeholder="Filtrar dispositivos" className="w-56" />
          <Segmented
            label="Barramento"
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
      <Resolve q={q} loading="Lendo os barramentos">
        {(d) => (bus === 'pcie' ? <Pcie list={d.pcie} find={find} /> : <Usb list={d.usb} find={find} />)}
      </Resolve>
    </Page>
  )
}

function Pcie({ list, find }: { list: PciDevice[]; find: string }) {
  const shown = useMemo(() => {
    const f = fold(find)
    return list
      .filter((d) => fold(`${d.name} ${d.class}`).includes(f))
      .sort((a, b) => Number(b.narrow) - Number(a.narrow) || b.link.maxWidth - a.link.maxWidth || a.name.localeCompare(b.name))
  }, [list, find])
  const narrow = list.filter((d) => d.narrow)
  return (
    <>
      {narrow.length > 0 && (
        <Note tone="warn">
          {plural(narrow.length, 'dispositivo usa', 'dispositivos usam')} menos pistas do que suporta. Em desktop, confira o slot e o encaixe da placa.
        </Note>
      )}
      <Card>
        {shown.length === 0 ? (
          <Empty title="Nenhum dispositivo encontrado" />
        ) : (
          <Table>
            <thead>
              <tr>
                <Th>Dispositivo</Th>
                <Th>Tipo</Th>
                <Th>
                  <Term k="PCIe">Atual</Term>
                </Th>
                <Th>Máximo</Th>
                <Th>Situação</Th>
              </tr>
            </thead>
            <tbody>
              {shown.map((d) => (
                <Tr key={d.instanceId}>
                  <Td className="font-medium">
                    {d.name}
                    {d.location && <div className="num text-[12px] font-normal text-mute">{d.location}</div>}
                  </Td>
                  <Td className="text-mute">{d.class}</Td>
                  <Td className="num">{linkText(d.link)}</Td>
                  <Td className="num text-mute">
                    {d.link.maxGen}.0 x{d.link.maxWidth}
                  </Td>
                  <Td>
                    {d.narrow ? (
                      <Badge tone="warn">Menos pistas</Badge>
                    ) : d.slow ? (
                      <Badge tip="A maioria dos dispositivos reduz a geração em repouso e sobe quando há uso.">Economia de energia</Badge>
                    ) : (
                      <span className="text-mute">No máximo</span>
                    )}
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

function Usb({ list, find }: { list: UsbDevice[]; find: string }) {
  const [hubs, setHubs] = useState(false)
  const shown = useMemo(() => {
    const f = fold(find)
    return list
      .filter((d) => (hubs || !d.isHub) && fold(`${d.name} ${d.class} ${d.hub}`).includes(f))
      .sort((a, b) => Number(b.belowCapability) - Number(a.belowCapability) || (b.speedMbps ?? 0) - (a.speedMbps ?? 0) || a.name.localeCompare(b.name))
  }, [list, find, hubs])
  const slow = list.filter((d) => d.belowCapability)
  return (
    <>
      {slow.length > 0 && (
        <Note tone="warn">
          {plural(slow.length, 'dispositivo aceita', 'dispositivos aceitam')} USB 3 mas está em porta ou cabo USB 2. Troque para uma porta SuperSpeed.
        </Note>
      )}
      <Card
        action={
          <Segmented
            label="Mostrar hubs"
            options={[
              { value: 0, label: 'Dispositivos' },
              { value: 1, label: 'Com hubs' },
            ]}
            value={hubs ? 1 : 0}
            onChange={(v) => setHubs(v === 1)}
          />
        }
      >
        {shown.length === 0 ? (
          <Empty title="Nenhum dispositivo USB encontrado" />
        ) : (
          <Table>
            <thead>
              <tr>
                <Th>Dispositivo</Th>
                <Th>Tipo</Th>
                <Th>Porta</Th>
                <Th>Identificação</Th>
                <Th right>Velocidade</Th>
                <Th>Situação</Th>
              </tr>
            </thead>
            <tbody>
              {shown.map((d) => (
                <Tr key={`${d.hub}${d.port}${d.instanceId}`}>
                  <Td className="font-medium">{d.name}</Td>
                  <Td className="text-mute">{d.class}</Td>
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
                  <Td>{d.belowCapability ? <Badge tone="warn">Abaixo do suportado</Badge> : <span className="text-mute">Normal</span>}</Td>
                </Tr>
              ))}
            </tbody>
          </Table>
        )}
      </Card>
    </>
  )
}
