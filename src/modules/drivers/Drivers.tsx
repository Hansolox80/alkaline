import { ArrowUpRight, Check, CircuitBoard, Copy, Gpu, RefreshCw, Settings2, TriangleAlert } from 'lucide-react'
import { useEffect, useState, type ReactNode } from 'react'
import { Badge, Button, Card, cn, Empty, IconButton, KV, Meter, Note, Page, Resolve, SearchInput, Table, Td, Th, Toggle, Tr } from '@/components/ui'
import { openExternal } from '@/lib/app'
import { ago, driverDate, fold, isoDate, plural, size } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import { useJob } from '@/lib/job'
import { persisted, useStore } from '@/lib/store'
import { toast } from '@/lib/toast'
import type { BoardDriver, DeviceProblem, DriverOffer, DriverPackage, DriversInfo, GpuDriver, LatestDriver, OfficialLink } from '@/types/ipc'

const prefs = persisted('alkaline.drivers', { online: false })

export default function Drivers() {
  const q = useApi('drivers.info')
  const job = useJob('drivers.status', 'drivers.check', 'drivers.stop', 400)
  const { online } = useStore(prefs)
  const [reading, setReading] = useState(false)
  const { refresh } = q
  // Terminada a consulta, a página é lida de novo com o resultado.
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
      title="Central de drivers"
      subtitle="O que está instalado, o que falhou e as páginas oficiais"
      action={
        <Button variant="primary" icon={RefreshCw} busy={reading || running} onClick={() => void verify()}>
          Verificar tudo
        </Button>
      }
    >
      <Card>
        <div className="flex flex-wrap items-center gap-x-6 gap-y-3">
          <label className="flex min-w-0 flex-1 basis-96 items-center gap-3">
            <Toggle label="Procurar versões novas na internet" checked={online} disabled={running} onChange={(v) => prefs.set({ online: v })} />
            <span>
              <span className="block text-[13px] font-medium">Procurar versões novas na internet</span>
              <span className="block text-[12.5px] text-mute">Pergunta aos fabricantes e ao Windows Update. Envia só o modelo das peças.</span>
            </span>
          </label>
          {running ? (
            <div className="flex w-72 items-center gap-3">
              <div className="min-w-0 flex-1">
                <p className="mb-1.5 truncate text-[12.5px] text-mute">{job.data?.step ?? 'Começando'}</p>
                <Meter label="Progresso" value={job.data?.percent ?? 0} max={100} />
              </div>
              <Button size="sm" onClick={() => void job.stop()}>
                Cancelar
              </Button>
            </div>
          ) : (
            <span className="text-[12.5px] text-mute">{q.data?.checkedAt ? `Última consulta: ${ago(q.data.checkedAt)}` : 'Nenhuma consulta feita ainda'}</span>
          )}
        </div>
      </Card>
      <Resolve q={q} loading="Lendo os drivers instalados">
        {(d) => <Content d={d} />}
      </Resolve>
    </Page>
  )
}

function Content({ d }: { d: DriversInfo }) {
  const failing = d.problems.filter((p) => !p.disabled)
  const disabled = d.problems.filter((p) => p.disabled)
  return (
    <>
      <div className="grid items-start gap-5 xl:grid-cols-2">
        <Card title="Placa de vídeo">
          {d.gpus.length === 0 ? (
            <Empty icon={Gpu} title="Nenhuma placa de vídeo encontrada" />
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
        title="Dispositivos com erro"
        subtitle="O mesmo estado que o Gerenciador de Dispositivos mostra"
        action={
          <div className="flex gap-2">
            <Button size="sm" icon={Settings2} onClick={() => void openExternal('devmgmt.msc')}>
              Gerenciador de Dispositivos
            </Button>
            <Button size="sm" onClick={() => void openExternal('ms-settings:windowsupdate-optionalupdates')}>
              Atualizações opcionais
            </Button>
          </div>
        }
      >
        {failing.length === 0 ? (
          <p className="flex items-center gap-2 text-[13px]">
            <Check size={16} className="text-ok-2" aria-hidden />
            Todos os dispositivos conectados estão funcionando.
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
            {plural(disabled.length, 'dispositivo desativado', 'dispositivos desativados')} no Windows: {disabled.map((p) => p.name).join(', ')}. Não é erro; ative no Gerenciador de Dispositivos se fizer falta.
          </p>
        )}
      </Card>
      {(d.offers || d.offersError) && <Offers list={d.offers} error={d.offersError} />}
      <Packages list={d.packages} />
    </>
  )
}

/** Situação em relação à última consulta. */
function State({ newer, latest, basic }: { newer: boolean | null; latest: LatestDriver | null; basic?: boolean }) {
  if (basic) return <Badge tone="crit">Sem driver do fabricante</Badge>
  if (newer) return <Badge tone="warn">Versão nova</Badge>
  if (newer === false) return <Badge tone="ok">Atualizado</Badge>
  return latest ? null : <Badge tip="Ligue a busca na internet e clique em Verificar tudo">Não consultado</Badge>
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
  const update = (g.newer || g.basic) && g.latest
  return (
    <div className="py-4 first:pt-0 last:pb-0">
      <div className="mb-2.5 flex items-start justify-between gap-3">
        <p className="min-w-0 text-[13px] font-medium">{g.name}</p>
        <State newer={g.newer} latest={g.latest} basic={g.basic} />
      </div>
      <KV
        rows={[
          ['Instalado', g.basic ? 'Driver básico do Windows' : [g.version, g.dateMs && driverDate(g.dateMs)].filter(Boolean).join(' · ') || null],
          ...(g.latest ? [['Mais recente', published(g.latest)] as [string, string]] : []),
        ]}
      />
      {g.note && <p className="mt-2 text-[12.5px] text-mute">{g.note}</p>}
      <div className="mt-3 flex gap-2">
        {update ? <Open link={{ label: `Baixar a ${update.version}`, url: update.url }} primary /> : <Open link={g.link} />}
      </div>
    </div>
  )
}

function BoardCard({ b }: { b: BoardDriver }) {
  const tag = b.serviceTag
  return (
    <Card title={b.notebook ? 'Notebook e BIOS' : 'Placa-mãe e BIOS'} action={b.latest || b.newer !== null ? <State newer={b.newer} latest={b.latest} /> : undefined}>
      {b.model || b.version ? (
        <KV
          rows={[
            ['Modelo', b.model && b.maker && !b.model.startsWith(b.maker) ? `${b.maker} ${b.model}` : (b.model ?? b.maker)],
            ['BIOS instalada', [b.version, b.date && isoDate(b.date)].filter(Boolean).join(' · ') || null],
            ...(b.latest ? [['BIOS mais recente', published(b.latest)] as [string, string]] : []),
            ...(tag
              ? [
                  [
                    'Etiqueta de serviço',
                    <span key="tag" className="inline-flex items-center gap-1">
                      {tag}
                      <IconButton
                        icon={Copy}
                        label="Copiar etiqueta de serviço"
                        onClick={() => {
                          void navigator.clipboard.writeText(tag).then(() => toast.ok('Etiqueta copiada.'))
                        }}
                      />
                    </span>,
                  ] as [string, ReactNode],
                ]
              : []),
          ]}
        />
      ) : (
        <Empty icon={CircuitBoard} title="Este PC não informa a placa-mãe" />
      )}
      {b.note && <p className="mt-2 text-[12.5px] text-mute">{b.note}</p>}
      <p className="mt-3 text-[12.5px] text-mute">
        {tag ? 'Na página da Dell, informe a etiqueta de serviço para ver só o que serve neste PC. ' : ''}
        Atualize a BIOS só com o PC na tomada e sem desligar no meio.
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
          {p.what} <span className="text-mute">(código {p.code})</span>
        </p>
        <p className="mt-0.5 text-[12.5px] text-mute">{p.fix}</p>
      </div>
      <div className="flex gap-2">
        {id && (
          <Button
            size="sm"
            icon={Copy}
            tip={id}
            onClick={() => {
              void navigator.clipboard.writeText(id).then(() => toast.ok('Código do hardware copiado.'))
            }}
          >
            Copiar código
          </Button>
        )}
        {p.link && <Open link={p.link} />}
      </div>
    </div>
  )
}

function Offers({ list, error }: { list: DriverOffer[] | null; error: string | null }) {
  return (
    <Card
      title="Oferecidos pelo Windows Update"
      subtitle="Drivers que a Microsoft já testou com este hardware"
      action={
        list?.length ? (
          <Button size="sm" variant="primary" onClick={() => void openExternal('ms-settings:windowsupdate-optionalupdates')}>
            Instalar pelo Windows Update
          </Button>
        ) : undefined
      }
    >
      {error && <Note tone="warn">{error}</Note>}
      {list?.length === 0 && (
        <p className="flex items-center gap-2 text-[13px]">
          <Check size={16} className="text-ok-2" aria-hidden />
          Nenhum driver novo para este PC.
        </p>
      )}
      {!!list?.length && (
        <Table>
          <thead>
            <tr>
              <Th>Driver</Th>
              <Th>Tipo</Th>
              <Th>Versão</Th>
              <Th right>Data</Th>
              <Th right>Tamanho</Th>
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
  const [text, setText] = useState('')
  const want = fold(text)
  const rows = list.filter((p) => !want || fold(`${p.name} ${p.kind} ${p.provider}`).includes(want))
  return (
    <Card
      title="Outros drivers instalados"
      subtitle="Só os de fabricantes. Os da Microsoft são atualizados junto com o Windows."
      action={list.length > 8 ? <SearchInput className="w-60" value={text} onChange={setText} placeholder="Buscar driver" /> : undefined}
    >
      {rows.length === 0 ? (
        <Empty title={text ? 'Nada com este nome' : 'Nenhum driver de fabricante instalado'}>{!text && 'Este PC usa só os drivers que vêm com o Windows.'}</Empty>
      ) : (
        <Table className={cn(rows.length > 12 && 'max-h-[460px]')}>
          <thead>
            <tr>
              <Th>Dispositivo</Th>
              <Th>Tipo</Th>
              <Th>Versão</Th>
              <Th right>Data</Th>
              <Th right>Página</Th>
            </tr>
          </thead>
          <tbody>
            {rows.map((p, i) => (
              <Tr key={i}>
                <Td>
                  <p className="font-medium">{p.name}</p>
                  <p className="text-[12px] text-mute">
                    {p.provider}
                    {p.devices > 1 && ` · atende ${plural(p.devices, 'dispositivo', 'dispositivos')}`}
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
