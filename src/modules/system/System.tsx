import { Badge, Card, Donut, KV, Note, Page, Resolve, SectionTitle, Table, Td, Term, Th, Tr, toneFor, type Row } from '@/components/ui'
import { bits, clock, date, dateTime, diskSize, driverDate, duration, hertz, isoDate, mem, num, pct, plural } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import { useNow } from '@/lib/telemetry'
import type { SystemInfo, Volume } from '@/types/ipc'

const yes = (v: boolean | null, on = 'Ativo', off = 'Desativado') => (v === null ? null : v ? on : off)
export const join = (...p: (string | null | undefined)[]) => p.filter(Boolean).join(' ') || null

export default function System() {
  const q = useApi('system.info')
  return (
    <Page title="Sistema" subtitle="Ficha completa do Windows e das peças instaladas">
      <Resolve q={q} loading="Lendo o hardware">
        {(d) => <Content d={d} />}
      </Resolve>
    </Page>
  )
}

function Content({ d }: { d: SystemInfo }) {
  const now = useNow(30_000)
  const { os, cpu, smbios: b, memory: m } = d
  const t = cpu.topology
  const osRows: Row[] = [
    ['Edição', os.name],
    ['Versão', join(os.version, `(compilação ${os.build})`)],
    ['Nome do PC', os.hostname],
    ['Instalado em', os.installMs && date(os.installMs)],
    ['Ligado há', duration(Math.max(0, now - os.bootMs))],
    ['Inicialização', os.uefi === null ? null : os.uefi ? 'UEFI' : 'BIOS legada'],
    ['Secure Boot', yes(os.secureBoot)],
    [<Term key="t" k="TPM" />, os.tpm],
    [<Term key="v" k="VBS" />, yes(os.vbs)],
    ['Integridade de memória', yes(os.hvci)],
  ]
  const board: Row[] = [
    ['Fabricante', b.boardMaker ?? b.systemMaker],
    ['Modelo da placa', join(b.boardProduct, b.boardVersion)],
    ['PC', join(b.systemMaker, b.systemProduct)],
    ['Tipo', b.chassis],
    ['BIOS', join(b.biosVendor, b.biosVersion)],
    ['Data da BIOS', b.biosDate && isoDate(b.biosDate)],
    ['Número de série', b.systemSerial ?? b.boardSerial],
    ['SMBIOS', b.version],
  ]
  const threads = t.eCores > 0 ? `${t.cores} (${t.pCores} P + ${t.eCores} E) / ${t.threads}` : `${t.cores} / ${t.threads}`
  const cpuRows: Row[] = [
    ['Núcleos / threads', threads],
    ['Clock base', cpu.baseMhz && clock(cpu.baseMhz)],
    ['Clock máximo na BIOS', b.cpuMaxMhz && clock(b.cpuMaxMhz)],
    ['Soquete', b.cpuSocket],
    ['Cache L1', t.l1d ? `${num(t.l1d / 1024)} KB dados + ${num(t.l1i / 1024)} KB instruções` : null],
    ['Cache L2', t.l2 ? mem(t.l2) : null],
    ['Cache L3', t.l3 ? mem(t.l3) : null],
    ['Virtualização', cpu.hypervisor ? 'Ativa (Hyper-V em uso)' : yes(cpu.virtualization, 'Ativa', 'Desativada na BIOS')],
    ['Família / modelo / stepping', `${cpu.family} / ${cpu.model} / ${cpu.stepping}`],
    ['Microcódigo', cpu.microcode],
  ]
  return (
    <>
      <div className="grid items-start gap-5 lg:grid-cols-2">
        <Card title="Windows">
          <KV rows={osRows} />
        </Card>
        <Card title="Placa-mãe e BIOS">
          <KV rows={board} />
        </Card>
      </div>

      <Card title="Processador" subtitle={cpu.name}>
        <KV cols={2} rows={cpuRows} />
        <div className="mt-4 flex flex-wrap gap-1.5">
          {cpu.features.map((f) => (
            <Badge key={f}>{f}</Badge>
          ))}
        </div>
      </Card>

      <Memory d={d} />

      <div className="grid items-start gap-5 lg:grid-cols-2">
        <Card title="Placas de vídeo">
          {d.gpus.length === 0 && <Note>Nenhum adaptador de vídeo encontrado.</Note>}
          {d.gpus.map((g) => (
            <div key={g.id} className="mb-4 last:mb-0">
              <div className="mb-1 flex items-center gap-2 font-medium">
                {g.name} {g.integrated && <Badge>Integrada</Badge>}
              </div>
              <KV
                rows={[
                  ['Memória dedicada', g.vram ? mem(g.vram) : 'Compartilhada com a RAM'],
                  ['Driver', g.driverVersion],
                  ['Data do driver', g.driverDateMs && driverDate(g.driverDateMs)],
                ]}
              />
            </div>
          ))}
        </Card>
        <Card title="Monitores">
          {d.monitors.length === 0 && <Note>Nenhum monitor ativo.</Note>}
          {d.monitors.map((s) => (
            <div key={s.device} className="mb-4 last:mb-0">
              <div className="mb-1 flex items-center gap-2 font-medium">
                {s.name} {s.primary && d.monitors.length > 1 && <Badge>Principal</Badge>}
              </div>
              <KV
                rows={[
                  ['Resolução', `${s.current.width}×${s.current.height}${s.native && (s.native[0] !== s.current.width || s.native[1] !== s.current.height) ? ` (nativa ${s.native[0]}×${s.native[1]})` : ''}`],
                  ['Frequência', s.current.hz + 1 < s.maxHz ? <span className="text-warn">{s.current.hz} Hz (aceita {s.maxHz} Hz)</span> : hertz(s.current.hz)],
                  ['HDR', s.hdr === null ? null : { on: 'Ligado', off: 'Disponível, desligado', unsupported: 'Não suportado' }[s.hdr]],
                  ['Ligado em', s.adapter],
                ]}
              />
            </div>
          ))}
        </Card>
      </div>

      <SectionTitle>Armazenamento</SectionTitle>
      <div className="grid grid-cols-[repeat(auto-fill,minmax(250px,1fr))] gap-5">
        {d.volumes.filter((v) => v.total > 0).map((v) => (
          <VolumeCard key={v.letter} v={v} />
        ))}
      </div>
      <Card title="Unidades físicas">
        <Table>
          <thead>
            <tr>
              <Th>Modelo</Th>
              <Th>Interface</Th>
              <Th right>Capacidade</Th>
              <Th>Volumes</Th>
              <Th>Firmware</Th>
              <Th>Número de série</Th>
            </tr>
          </thead>
          <tbody>
            {d.disks.map((x) => (
              <Tr key={x.index}>
                <Td className="font-medium">{x.model}</Td>
                <Td className="num">{busLabel(x)}</Td>
                <Td right>{diskSize(x.size)}</Td>
                <Td>{x.letters.join(' ') || '—'}</Td>
                <Td className="selectable num">{x.firmware ?? '—'}</Td>
                <Td className="selectable num">{x.serial ?? '—'}</Td>
              </Tr>
            ))}
          </tbody>
        </Table>
      </Card>

      <Card title="Adaptadores de rede">
        <Table>
          <thead>
            <tr>
              <Th>Adaptador</Th>
              <Th>Tipo</Th>
              <Th>Estado</Th>
              <Th right>Velocidade</Th>
              <Th>MAC</Th>
            </tr>
          </thead>
          <tbody>
            {d.nics.map((n) => (
              <Tr key={n.name + n.mac}>
                <Td>
                  <div className="font-medium">{n.name}</div>
                  <div className="text-[12.5px] text-mute">{n.description}</div>
                </Td>
                <Td>{n.kind}</Td>
                <Td>{n.up ? 'Conectado' : <span className="text-mute">Desconectado</span>}</Td>
                <Td right>{n.up && n.linkBps ? bits(n.linkBps) : '—'}</Td>
                <Td className="selectable num">{n.mac ?? '—'}</Td>
              </Tr>
            ))}
          </tbody>
        </Table>
      </Card>
      <p className="num text-[12.5px] text-mute">Último início do Windows: {dateTime(os.bootMs)}</p>
      {m.installed > m.total * 1.08 && (
        <p className="num text-[12.5px] text-mute">
          {mem(m.installed - m.total)} de RAM estão reservados pelo hardware, normalmente para o vídeo integrado.
        </p>
      )}
    </>
  )
}

export const busLabel = (x: { bus: string; media: string; link: { gen: number; width: number } | null }) => {
  const media = x.media === 'ssd' ? 'SSD' : x.media === 'hdd' ? 'HD' : null
  return [media, x.bus, x.link && `PCIe ${x.link.gen}.0 x${x.link.width}`].filter(Boolean).join(' · ')
}

function VolumeCard({ v }: { v: Volume }) {
  const used = ((v.total - v.free) / v.total) * 100
  return (
    <section className="card-surface flex items-center gap-4 p-4">
      <Donut value={used} size={84} tone={toneFor(used, 90, 97)} label={`${v.letter} ${pct(used)} ocupado`}>
        <span className="num text-[16px] font-semibold">{pct(used)}</span>
      </Donut>
      <div className="min-w-0">
        <div className="truncate font-medium">
          {v.letter} {v.label}
        </div>
        <div className="num text-[13px] text-mute">{mem(v.free, 0)} livres</div>
        <div className="num text-[13px] text-mute">
          de {mem(v.total, 0)} · {v.fs}
        </div>
      </div>
    </section>
  )
}

function Memory({ d }: { d: SystemInfo }) {
  const m = d.memory
  const sticks = d.smbios.memory
  const filled = sticks.filter((s) => s.size)
  const summary = [
    mem(m.installed || m.total, 0),
    m.kind,
    m.configured && `${num(m.configured)} MT/s`,
    m.channels && (m.channels === 1 ? 'canal único' : m.channels === 2 ? 'canal duplo' : `${m.channels} canais`),
  ]
  return (
    <Card title="Memória RAM" subtitle={summary.filter(Boolean).join(' · ')}>
      {sticks.length === 0 ? (
        <Note>A BIOS deste PC não publica os dados dos módulos.</Note>
      ) : (
        <Table>
          <thead>
            <tr>
              <Th>Slot</Th>
              <Th right>Capacidade</Th>
              <Th>Tipo</Th>
              <Th right>Velocidade atual</Th>
              <Th right>Velocidade do módulo</Th>
              <Th>Fabricante</Th>
              <Th>Part number</Th>
              <Th right>Tensão</Th>
              <Th right>Ranks</Th>
            </tr>
          </thead>
          <tbody>
            {sticks.map((s, i) => (
              <Tr key={s.slot + i}>
                <Td>
                  <div className="font-medium">{s.slot}</div>
                  {s.bank && <div className="text-[12px] text-mute">{s.bank}</div>}
                </Td>
                {s.size ? (
                  <>
                    <Td right>{mem(s.size, 0)}</Td>
                    <Td>{join(s.kind, s.form) ?? '—'}</Td>
                    <Td right>{s.configured ? `${num(s.configured)} MT/s` : '—'}</Td>
                    <Td right>{s.speed ? `${num(s.speed)} MT/s` : '—'}</Td>
                    <Td>{s.manufacturer ?? '—'}</Td>
                    <Td className="selectable num">{s.part ?? '—'}</Td>
                    <Td right>{s.voltage ? `${num(s.voltage, 2)} V` : '—'}</Td>
                    <Td right>{s.rank ?? '—'}</Td>
                  </>
                ) : (
                  <Td colSpan={8} className="text-mute">
                    Vazio
                  </Td>
                )}
              </Tr>
            ))}
          </tbody>
        </Table>
      )}
      <div className="num mt-3 flex flex-wrap gap-x-6 gap-y-1 text-[13px] text-mute">
        {sticks.length > 0 && (
          <span>
            {plural(filled.length, 'módulo', 'módulos')} em {plural(sticks.length, 'slot', 'slots')}
          </span>
        )}
        {d.smbios.memoryMax && <span>Máximo segundo a BIOS: {mem(d.smbios.memoryMax, 0)}</span>}
        {m.timings.map((t) => (
          <span key={t.slot}>
            {t.slot}: {t.text}
          </span>
        ))}
        {m.timings.length === 0 && <span>Latências (CL): exigem o componente de sensores no modo completo.</span>}
      </div>
    </Card>
  )
}
