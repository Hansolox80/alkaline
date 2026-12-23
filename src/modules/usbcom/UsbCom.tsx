import { Bluetooth, Camera, Gamepad2, HardDrive, Headphones, Mouse, Network, Printer, RefreshCw, Smartphone, Trash2, Undo2, Unlink, Usb, Cable, type LucideIcon } from 'lucide-react'
import { useEffect, useState } from 'react'
import { ask, Badge, Button, Card, Checkbox, cn, Empty, Meter, Note, Page, Resolve, SearchInput, Segmented, Stat, Table, Td, Th, Tr } from '@/components/ui'
import { useApp } from '@/lib/app'
import { fail } from '@/lib/fail'
import { ago, fold, num, plural } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import { toast } from '@/lib/toast'
import type { DeviceKind, UsbGroup, UsbList } from '@/types/ipc'

const KINDS: Record<DeviceKind, { icon: LucideIcon; label: string }> = {
  serial: { icon: Cable, label: 'Porta serial' },
  storage: { icon: HardDrive, label: 'Armazenamento' },
  audio: { icon: Headphones, label: 'Áudio' },
  camera: { icon: Camera, label: 'Câmera' },
  input: { icon: Mouse, label: 'Teclado, mouse ou controle' },
  phone: { icon: Smartphone, label: 'Celular ou portátil' },
  network: { icon: Network, label: 'Rede' },
  printer: { icon: Printer, label: 'Impressora' },
  other: { icon: Usb, label: 'Outro' },
}

export default function UsbComPage() {
  const q = useApi('usbcom.list')
  const [working, setWorking] = useState(false)
  const job = useApi('usbcom.status', undefined, { every: working ? 300 : undefined })
  const running = job.data?.running ?? false
  const { refresh } = q
  // Ao terminar, a lista é lida de novo e os erros aparecem.
  useEffect(() => {
    if (!working || running) return
    setWorking(false)
    const failed = job.data?.failed ?? []
    if (failed.length) toast.error(`${plural(failed.length, 'item falhou', 'itens falharam')}: ${failed.slice(0, 3).join('; ')}`)
    void refresh()
  }, [working, running, job.data, refresh])
  const act = async (f: () => Promise<unknown>) => {
    try {
      await f()
      await job.refresh()
      setWorking(true)
    } catch (e) {
      fail(e)
    }
  }
  const undo = q.data?.undo ?? 0
  return (
    <Page
      title="USB e portas COM"
      subtitle="Dispositivos que já não estão conectados e números COM que ficaram presos"
      action={
        <div className="flex gap-2">
          {undo > 0 && (
            <Button icon={Undo2} disabled={running} onClick={() => void act(() => api('usbcom.undo'))}>
              Desfazer remoção
            </Button>
          )}
          <Button icon={RefreshCw} disabled={running} onClick={() => void refresh()}>
            Atualizar
          </Button>
        </div>
      }
    >
      {running && job.data && (
        <Card>
          <div className="num mb-2 flex justify-between text-[13.5px]">
            <span className="truncate">{job.data.current ?? 'Preparando'}</span>
            <span className="text-mute">
              {num(job.data.done)} de {num(job.data.total)}
            </span>
          </div>
          <Meter value={job.data.done} max={Math.max(1, job.data.total)} label="Progresso" />
        </Card>
      )}
      <Resolve q={q} loading="Lendo os dispositivos do Windows">
        {(d) => <Content d={d} busy={running} onAct={act} onChange={refresh} />}
      </Resolve>
    </Page>
  )
}

function Content({ d, busy, onAct, onChange }: { d: UsbList; busy: boolean; onAct: (f: () => Promise<unknown>) => Promise<void>; onChange: () => Promise<void> }) {
  const elevated = useApp()?.elevated ?? false
  const [scope, setScope] = useState<'absent' | 'all'>('absent')
  const [text, setText] = useState('')
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set())
  const absent = d.groups.filter((g) => !g.present)
  const stuck = d.ports.filter((p) => p.state === 'stuck')
  const chosen = absent.filter((g) => picked.has(g.id))
  const rows = d.groups.filter((g) => (scope === 'all' || !g.present) && fold(`${g.name} ${g.manufacturer ?? ''} ${g.ports.map((p) => `COM${p}`).join(' ')}`).includes(fold(text.trim())))
  const selectable = rows.filter((g) => !g.present)
  const all = selectable.length > 0 && selectable.every((g) => picked.has(g.id))
  const toggle = (ids: string[], on: boolean) =>
    setPicked((s) => {
      const n = new Set(s)
      for (const id of ids) if (on) n.add(id)
      else n.delete(id)
      return n
    })
  const remove = async () => {
    const bt = chosen.filter((g) => g.bluetooth).length
    const ok = await ask({
      title: `Remover ${plural(chosen.length, 'dispositivo ausente', 'dispositivos ausentes')}?`,
      body: `O Windows esquece a configuração e reinstala o driver na próxima conexão. Uma cópia de cada um fica guardada para desfazer.${bt ? ` ${plural(bt, 'item é', 'itens são')} Bluetooth e pode ser preciso parear de novo.` : ''}`,
      confirm: 'Remover',
      danger: true,
    })
    if (!ok) return
    await onAct(() => api('usbcom.remove', { ids: chosen.map((g) => g.id) }))
    setPicked(new Set())
  }
  const free = async () => {
    try {
      await api('usbcom.free', { ports: stuck.map((p) => p.number) })
      toast.ok(`${plural(stuck.length, 'número COM liberado', 'números COM liberados')}.`)
    } catch (e) {
      fail(e)
    }
    await onChange()
  }
  return (
    <>
      <Card>
        <div className="grid grid-cols-2 gap-6 lg:grid-cols-4">
          <Stat label="Conectados" value={num(d.groups.length - absent.length)} hint="Dispositivos USB e portas seriais" />
          <Stat label="Ausentes" value={num(absent.length)} hint="Já usados neste PC e desconectados" />
          <Stat label="Portas COM reservadas" value={num(d.ports.length)} hint={d.ports.length ? d.ports.map((p) => `COM${p.number}`).join(', ') : 'Nenhuma'} />
          <Stat label="COM presas" value={num(stuck.length)} tone={stuck.length ? 'warn' : 'neutral'} hint={stuck.length ? `${stuck.map((p) => `COM${p.number}`).join(', ')}: reservadas sem nenhum dispositivo` : 'Nenhum número preso'} />
        </div>
      </Card>
      {!elevated && (
        <Note
          action={
            <Button size="sm" onClick={() => void elevate()}>
              Reiniciar como Admin
            </Button>
          }
        >
          A lista funciona assim. Remover dispositivos e liberar números COM exige o modo completo.
        </Note>
      )}
      <Card>
        <div className="mb-4 flex flex-wrap items-center gap-3">
          <SearchInput className="w-60" value={text} onChange={setText} placeholder="Buscar nome ou COM3" />
          <Segmented
            label="Mostrar"
            value={scope}
            onChange={setScope}
            options={[
              { value: 'absent', label: 'Somente ausentes' },
              { value: 'all', label: 'Todos' },
            ]}
          />
          <div className="ml-auto flex gap-2">
            <Button icon={Unlink} disabled={!elevated || busy || !stuck.length} onClick={() => void free()}>
              Liberar números COM presos
            </Button>
            <Button variant="danger" icon={Trash2} disabled={!elevated || busy || !chosen.length} onClick={() => void remove()}>
              Remover {chosen.length ? num(chosen.length) : ''} {chosen.length === 1 ? 'selecionado' : 'selecionados'}
            </Button>
          </div>
        </div>
        {rows.length === 0 ? (
          <Empty icon={Usb} title={text ? 'Nada com este nome' : 'Nenhum dispositivo ausente'}>
            {!text && 'Tudo que o Windows conhece está conectado agora.'}
          </Empty>
        ) : (
          <Table>
            <thead>
              <tr>
                <Th className="w-9">
                  <Checkbox label="Selecionar todos os ausentes" checked={all} indeterminate={!all && selectable.some((g) => picked.has(g.id))} disabled={!selectable.length} onChange={(on) => toggle(selectable.map((g) => g.id), on)} />
                </Th>
                <Th>Dispositivo</Th>
                <Th>Portas</Th>
                <Th right>Última conexão</Th>
                <Th right>Estado</Th>
              </tr>
            </thead>
            <tbody>
              {rows.map((g) => (
                <Row key={g.id} g={g} checked={picked.has(g.id)} onCheck={(on) => toggle([g.id], on)} />
              ))}
            </tbody>
          </Table>
        )}
      </Card>
    </>
  )
}

function Row({ g, checked, onCheck }: { g: UsbGroup; checked: boolean; onCheck: (on: boolean) => void }) {
  const k = g.kind === 'input' && /control|gamepad|xbox/i.test(g.name) ? { ...KINDS.input, icon: Gamepad2 } : KINDS[g.kind]
  return (
    <Tr selected={checked}>
      <Td>{!g.present && <Checkbox label={`Selecionar ${g.name}`} checked={checked} onChange={onCheck} />}</Td>
      <Td className="w-full max-w-0">
        <div className="flex items-center gap-3">
          <k.icon size={16} strokeWidth={1.7} className="shrink-0 text-mute" aria-label={k.label} />
          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <span className="truncate font-medium">{g.name}</span>
              {g.bluetooth && <Bluetooth size={13} className="shrink-0 text-mute" aria-label="Bluetooth" />}
            </div>
            <div className="truncate text-[12.5px] text-mute" data-tip={g.parts.map((p) => p.instanceId).join('\n')}>
              {[g.manufacturer, plural(g.parts.length, 'entrada no Windows', 'entradas no Windows')].filter(Boolean).join(' · ')}
            </div>
          </div>
        </div>
      </Td>
      <Td className="num whitespace-nowrap">{g.ports.length ? g.ports.map((p) => `COM${p}`).join(', ') : <span className="text-mute">—</span>}</Td>
      <Td right className="whitespace-nowrap text-mute">
        {g.lastSeen ? ago(g.lastSeen) : '—'}
      </Td>
      <Td right>
        <Badge>
          <span className={cn(!g.present && 'text-mute')}>{g.present ? 'Conectado' : 'Ausente'}</span>
        </Badge>
      </Td>
    </Tr>
  )
}
