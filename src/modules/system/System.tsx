import { Badge, Card, Donut, KV, Note, Page, Resolve, SectionTitle, Table, Td, Term, Th, Tr, toneFor, type Row } from '@/components/ui'
import { t, useI18n } from '@/i18n'
import { bits, clock, date, dateTime, diskSize, driverDate, duration, facts, isoDate, mem, mts, num, pct, size } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import { canGoFaster, refreshRate } from '@/lib/monitor'
import { useNow } from '@/lib/telemetry'
import type { SystemInfo, Volume } from '@/types/ipc'

const yes = (v: boolean | null, on = t('common.on'), off = t('common.offState')) => (v === null ? null : v ? on : off)
/** Maker and model, without repeating the maker when the model already starts with it. */
export const fullName = (maker: string | null, model: string | null) => (maker && model?.toLowerCase().startsWith(`${maker.toLowerCase()} `) ? model : join(maker, model))
export const join = (...p: (string | null | undefined)[]) => p.filter(Boolean).join(' ') || null

export default function System() {
  const { t } = useI18n()
  const q = useApi('system.info')
  return (
    <Page title={t('nav.hw.system.title')} subtitle={t('system.subtitle')}>
      <Resolve q={q} loading={t('system.loading')}>
        {(d) => <Content d={d} />}
      </Resolve>
    </Page>
  )
}

function Content({ d }: { d: SystemInfo }) {
  const { t } = useI18n()
  const now = useNow(30_000)
  const { os, cpu, smbios: b, memory: m } = d
  const { topology: chip } = cpu
  const osRows: Row[] = [
    [t('system.edition'), os.name],
    [t('common.version'), os.version ? t('system.versionBuild', { version: os.version, n: os.build }) : t('system.build', { n: os.build })],
    [t('system.pcName'), os.hostname],
    [t('system.installed'), os.installMs && date(os.installMs)],
    [t('system.uptime'), duration(Math.max(0, now - os.bootMs))],
    [t('system.bootMode'), os.uefi === null ? null : os.uefi ? 'UEFI' : t('system.legacyBios')],
    ['Secure Boot', yes(os.secureBoot)],
    [<Term key="t" k="TPM" />, os.tpm],
    [<Term key="v" k="VBS" />, yes(os.vbs)],
    [t('system.hvci'), yes(os.hvci)],
  ]
  const board: Row[] = [
    [t('common.maker'), b.boardMaker ?? b.systemMaker],
    [t('system.boardModel'), join(b.boardProduct, b.boardVersion)],
    ['PC', fullName(b.systemMaker, b.systemProduct)],
    [t('common.type'), b.chassis],
    ['BIOS', join(b.biosVendor, b.biosVersion)],
    [t('system.biosDate'), b.biosDate && isoDate(b.biosDate)],
    [t('common.serial'), b.systemSerial ?? b.boardSerial],
    ['SMBIOS', b.version],
  ]
  const threads = chip.eCores > 0 ? `${chip.cores} (${chip.pCores} P + ${chip.eCores} E) / ${chip.threads}` : `${chip.cores} / ${chip.threads}`
  const cpuRows: Row[] = [
    [t('system.cores'), threads],
    [t('system.baseClock'), cpu.baseMhz && (cpu.eBaseMhz ? `${clock(cpu.baseMhz)} (P) · ${clock(cpu.eBaseMhz)} (E)` : clock(cpu.baseMhz))],
    [t('system.biosMaxClock'), b.cpuMaxMhz && clock(b.cpuMaxMhz)],
    [t('system.socket'), b.cpuSocket],
    [t('system.cache', { level: 1 }), chip.l1d ? t('system.l1', { data: num(chip.l1d / 1024), code: num(chip.l1i / 1024) }) : null],
    [t('system.cache', { level: 2 }), chip.l2 ? mem(chip.l2) : null],
    [t('system.cache', { level: 3 }), chip.l3 ? mem(chip.l3) : null],
    [t('system.virtualization'), cpu.hypervisor ? t('system.hyperv') : yes(cpu.virtualization, t('system.virtOn'), t('system.virtOff'))],
    [t('system.family'), `${cpu.family} / ${cpu.model} / ${cpu.stepping}`],
    [t('system.microcode'), cpu.microcode],
  ]
  return (
    <>
      <div className="grid gap-5 lg:grid-cols-2">
        <Card title="Windows">
          <KV rows={osRows} />
        </Card>
        <Card title={t('system.board')}>
          <KV rows={board} />
        </Card>
      </div>

      <Card title={t('system.cpu')} subtitle={cpu.name}>
        <KV cols={2} rows={cpuRows} />
        <div className="mt-4 flex flex-wrap gap-x-1.5 gap-y-2.5">
          {cpu.features.map((f) => (
            <Badge key={f}>{f}</Badge>
          ))}
        </div>
      </Card>

      <Memory d={d} />

      <div className="grid gap-5 lg:grid-cols-2">
        <Card title={t('system.gpus')}>
          {d.gpus.length === 0 && <Note>{t('system.noGpu')}</Note>}
          {d.gpus.map((g) => (
            <div key={g.id} className="mb-4 last:mb-0">
              <div className="mb-1 flex items-center gap-2 font-medium">
                {g.name} {g.integrated && <Badge>{t('gpu.integrated')}</Badge>}
              </div>
              <KV
                rows={[
                  [t('system.vram'), g.vram ? mem(g.vram) : t('system.vramShared')],
                  ['Driver', g.driverVersion],
                  [t('system.driverDate'), g.driverDateMs && driverDate(g.driverDateMs)],
                ]}
              />
            </div>
          ))}
        </Card>
        <Card title={t('system.monitors')}>
          {d.monitors.length === 0 && <Note>{t('system.noMonitor')}</Note>}
          {d.monitors.map((s) => (
            <div key={s.device} className="mb-4 last:mb-0">
              <div className="mb-1 flex items-center gap-2 font-medium">
                {s.name} {s.primary && d.monitors.length > 1 && <Badge>{t('system.primary')}</Badge>}
              </div>
              <KV
                rows={[
                  [t('system.resolution'), `${s.current.width}×${s.current.height}${s.native && (s.native[0] !== s.current.width || s.native[1] !== s.current.height) ? t('system.native', { w: s.native[0], h: s.native[1] }) : ''}`],
                  [t('system.refresh'), canGoFaster(s) ? <span className="text-warn">{t('system.accepts', { hz: s.current.hz, max: s.maxHz })}</span> : refreshRate(s)],
                  ['HDR', s.hdr === null ? null : { on: t('system.hdrOn'), off: t('system.hdrOff'), unsupported: t('system.hdrNone') }[s.hdr]],
                  [t('system.connectedTo'), s.adapter],
                ]}
              />
            </div>
          ))}
        </Card>
      </div>

      <SectionTitle>{t('panel.storage')}</SectionTitle>
      <div className="grid grid-cols-[repeat(auto-fit,minmax(250px,1fr))] gap-5">
        {d.volumes.filter((v) => v.total > 0).map((v) => (
          <VolumeCard key={v.letter} v={v} />
        ))}
      </div>
      <Card title={t('system.physical')}>
        <Table>
          <thead>
            <tr>
              <Th>{t('common.model')}</Th>
              <Th right>{t('common.capacity')}</Th>
              <Th>Volumes</Th>
              <Th>Firmware</Th>
              <Th>{t('common.serial')}</Th>
            </tr>
          </thead>
          <tbody>
            {d.disks.map((x) => (
              <Tr key={x.index}>
                <Td grow sub={busLabel(x)}>
                  {x.model}
                </Td>
                <Td right>{diskSize(x.size)}</Td>
                <Td className="whitespace-nowrap">{x.letters.join(' ') || '—'}</Td>
                <Td className="selectable num whitespace-nowrap">{x.firmware ?? '—'}</Td>
                <Td className="selectable num whitespace-nowrap">{x.serial ?? '—'}</Td>
              </Tr>
            ))}
          </tbody>
        </Table>
      </Card>

      <Card title={t('system.adapters')}>
        <Table>
          <thead>
            <tr>
              <Th>{t('system.adapter')}</Th>
              <Th>{t('common.type')}</Th>
              <Th>{t('common.state')}</Th>
              <Th right>{t('common.speed')}</Th>
              <Th>MAC</Th>
            </tr>
          </thead>
          <tbody>
            {d.nics.map((n) => (
              <Tr key={n.name + n.mac}>
                <Td grow sub={n.description}>
                  {n.name}
                </Td>
                <Td className="whitespace-nowrap">{n.kind}</Td>
                <Td className="whitespace-nowrap">{n.up ? t('system.connected') : <span className="text-mute">{t('system.disconnected')}</span>}</Td>
                <Td right>{n.up && n.linkBps ? bits(n.linkBps) : '—'}</Td>
                <Td className="selectable num whitespace-nowrap">{n.mac ?? '—'}</Td>
              </Tr>
            ))}
          </tbody>
        </Table>
      </Card>
      <p className="num text-[12.5px] text-mute">{t('system.lastBoot', { when: dateTime(os.bootMs) })}</p>
      {m.installed > m.total * 1.08 && (
        <p className="num text-[12.5px] text-mute">
          {t('system.reserved', { size: mem(m.installed - m.total) })}
        </p>
      )}
    </>
  )
}

export const busLabel = (x: { bus: string; media: string; link: { gen: number; width: number } | null }) => {
  const media = x.media === 'ssd' ? 'SSD' : x.media === 'hdd' ? t('disks.hdd') : null
  return facts([media, x.bus, x.link && `PCIe ${x.link.gen}.0 x${x.link.width}`])
}

function VolumeCard({ v }: { v: Volume }) {
  const { t } = useI18n()
  const used = ((v.total - v.free) / v.total) * 100
  return (
    <section className="card-surface flex items-center gap-4 p-4">
      <Donut value={used} size={84} tone={toneFor(used, 90, 97)} label={t('panel.used', { drive: v.letter, p: pct(used) })}>
        <span className="num text-[16px] font-semibold">{pct(used)}</span>
      </Donut>
      <div className="min-w-0">
        <div className="truncate font-medium">
          {v.letter} {v.label}
        </div>
        <div className="num text-[13px] text-mute">{t('system.free', { size: size(v.free) })}</div>
        <div className="num text-[13px] text-mute">
          {t('system.of', { size: size(v.total), fs: v.fs })}
        </div>
      </div>
    </section>
  )
}

function Memory({ d }: { d: SystemInfo }) {
  const { t } = useI18n()
  const m = d.memory
  const sticks = d.smbios.memory
  const filled = sticks.filter((s) => s.size)
  const summary = [
    mem(m.installed || m.total, 0),
    m.kind,
    m.configured && mts(m.configured),
    m.channels && (m.channels === 1 ? t('system.single') : m.channels === 2 ? t('system.dual') : t('system.channels', { n: m.channels })),
  ]
  return (
    <Card title={t('system.ram')} subtitle={facts(summary)}>
      {sticks.length === 0 ? (
        <Note>{t('system.noModules')}</Note>
      ) : (
        <Table className="@container">
          <thead>
            <tr>
              <Th>Slot</Th>
              <Th right>{t('common.capacity')}</Th>
              <Th>{t('common.type')}</Th>
              <Th right>{t('system.speedNow')}</Th>
              <Th>{t('common.maker')}</Th>
              <Th right className="@max-2xl:hidden">
                {t('common.voltage')}
              </Th>
              <Th right className="@max-2xl:hidden">
                Ranks
              </Th>
            </tr>
          </thead>
          <tbody>
            {sticks.map((s, i) => (
              <Tr key={s.slot + i}>
                <Td className="whitespace-nowrap">
                  <div className="font-medium">{s.slot}</div>
                  {s.bank && <div className="text-[12px] text-mute">{s.bank}</div>}
                </Td>
                {s.size ? (
                  <>
                    <Td right>{mem(s.size, 0)}</Td>
                    <Td>
                      {join(s.kind, s.form) ?? '—'}
                      {/* In a narrow window, the last two columns come here. */}
                      <div className="num text-[12px] whitespace-nowrap text-mute @2xl:hidden">{facts([s.voltage && `${num(s.voltage, 2)} V`, s.rank && `Ranks: ${s.rank}`])}</div>
                    </Td>
                    <Td right>
                      {s.configured ? mts(s.configured) : '—'}
                      {s.speed && <div className="text-[12px] text-mute">{t('system.speedModule', { v: mts(s.speed) })}</div>}
                    </Td>
                    <Td className="selectable num">
                      {s.manufacturer ?? '—'}
                      {s.part && <div className="text-[12px] text-mute">{s.part}</div>}
                    </Td>
                    <Td right className="@max-2xl:hidden">
                      {s.voltage ? `${num(s.voltage, 2)} V` : '—'}
                    </Td>
                    <Td right className="@max-2xl:hidden">
                      {s.rank ?? '—'}
                    </Td>
                  </>
                ) : (
                  <Td colSpan={6} className="text-mute">
                    {t('common.empty')}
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
            {t('system.modulesInSlots', { modules: filled.length, slots: sticks.length })}
          </span>
        )}
        {d.smbios.memoryMax && <span>{t('system.maxMemory', { size: mem(d.smbios.memoryMax, 0) })}</span>}
        {m.timings.map((t) => (
          <span key={t.slot}>
            {t.slot}: {t.text}
          </span>
        ))}
        {m.timings.length === 0 && <span>{t('system.noTimings')}</span>}
      </div>
    </Card>
  )
}
