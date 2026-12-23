import { CalendarClock, FolderOpen, Rocket, Store, Undo2, type LucideIcon } from 'lucide-react'
import { useMemo, useState } from 'react'
import { Badge, Card, cn, Empty, IconButton, Note, Page, Resolve, SearchInput, Segmented, Stat, Table, Td, Th, Toggle, Tr } from '@/components/ui'
import { fail } from '@/lib/fail'
import { date, dateTime, duration, fold, num, plural, size } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import type { StartupItem, StartupList } from '@/types/ipc'

const SOURCES: Record<StartupItem['source'], { label: string; icon: LucideIcon; tip: string }> = {
  run: { label: 'Registro', icon: Rocket, tip: 'Chave Run do Registro do Windows' },
  folder: { label: 'Pasta Inicializar', icon: FolderOpen, tip: 'Atalho na pasta Inicializar do Menu Iniciar' },
  task: { label: 'Tarefa agendada', icon: CalendarClock, tip: 'Tarefa que dispara ao ligar o PC ou ao entrar na conta' },
  app: { label: 'Microsoft Store', icon: Store, tip: 'Aplicativo da Microsoft Store com início automático' },
}
const IMPACT = { low: 'Baixo', medium: 'Médio', high: 'Alto' } as const

/** O Windows não mede todas as vezes, então uma medição antiga precisa dizer que é antiga. */
function bootHint({ boot, impactNeedsAdmin }: StartupList): string {
  if (!boot) return impactNeedsAdmin ? 'Medido pelo Windows, lido só como Administrador' : 'O Windows ainda não mediu'
  if (!boot.current) return `Medição de ${date(boot.ts)}. O Windows não mediu as seguintes.`
  return `${duration(boot.afterDesktopMs)} depois da área de trabalho, em ${dateTime(boot.ts)}`
}

export default function StartupPage() {
  const q = useApi('startup.list')
  return (
    <Page title="Inicialização" subtitle="O que abre junto com o Windows. Desativar não apaga nada: é o mesmo interruptor do Gerenciador de Tarefas">
      <Resolve q={q} loading="Lendo o Registro, as pastas e as tarefas agendadas">
        {(d) => <Content first={d} onChange={q.refresh} />}
      </Resolve>
    </Page>
  )
}

function Content({ first, onChange }: { first: StartupList; onChange: () => Promise<void> }) {
  const [scope, setScope] = useState<'all' | 'on' | 'off'>('all')
  const [text, setText] = useState('')
  const [busy, setBusy] = useState<string | null>(null)
  const d = first
  const on = d.items.filter((i) => i.enabled)
  const rows = useMemo(() => {
    const t = fold(text.trim())
    const list = d.items.filter((i) => (scope === 'all' || i.enabled === (scope === 'on')) && fold(`${i.name} ${i.publisher ?? ''} ${i.command}`).includes(t))
    // O que mais pesa na inicialização vem primeiro, depois a ordem alfabética.
    const weight = (i: StartupItem) => (i.impact ? { low: 1, medium: 2, high: 3 }[i.impact.level] : 0)
    return list.sort((a, b) => weight(b) - weight(a) || a.name.localeCompare(b.name))
  }, [d.items, scope, text])
  const set = async (i: StartupItem, enabled: boolean) => {
    setBusy(i.id)
    try {
      await api('startup.set', { id: i.id, on: enabled })
    } catch (e) {
      fail(e)
    }
    await onChange()
    setBusy(null)
  }
  const heavy = on.filter((i) => i.impact?.level === 'high').length
  const missing = on.filter((i) => i.missing).length
  return (
    <>
      <Card>
        <div className="grid grid-cols-2 gap-6 lg:grid-cols-4">
          <Stat label="Abrem com o Windows" value={num(on.length)} hint={plural(d.items.length - on.length, 'desativado', 'desativados')} />
          <Stat label="Impacto alto" value={d.impactNeedsAdmin ? '—' : num(heavy)} hint={d.impactNeedsAdmin ? 'Medição do Windows, lida só como Administrador' : 'Mais de 1 s de CPU ou 3 MB de disco'} />
          <Stat label="Tempo de inicialização" value={d.boot ? duration(d.boot.totalMs) : '—'} hint={bootHint(d)} />
          <Stat label="Programa removido" value={num(missing)} hint="Entradas que sobraram de desinstalações" />
        </div>
      </Card>
      <Card>
        <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
          <SearchInput className="w-64" value={text} onChange={setText} placeholder="Buscar programa" />
          <Segmented
            label="Mostrar"
            value={scope}
            onChange={setScope}
            options={[
              { value: 'all', label: 'Todos' },
              { value: 'on', label: 'Ativados' },
              { value: 'off', label: 'Desativados' },
            ]}
          />
        </div>
        {rows.length === 0 ? (
          <Empty icon={Rocket} title={d.items.length ? 'Nenhum programa com este filtro' : 'Nada abre junto com o Windows'} />
        ) : (
          <Table>
            <thead>
              <tr>
                <Th>Programa</Th>
                <Th>Origem</Th>
                <Th right>Impacto</Th>
                <Th right>Abre com o Windows</Th>
              </tr>
            </thead>
            <tbody>
              {rows.map((i) => (
                <Row key={i.id} i={i} busy={busy !== null} onSet={(v) => void set(i, v)} />
              ))}
            </tbody>
          </Table>
        )}
        <p className="num mt-4 text-[13px] text-mute">{plural(rows.length, 'entrada', 'entradas')}. As tarefas do próprio Windows não aparecem aqui.</p>
      </Card>
      {d.items.some((i) => i.needsAdmin) && <Note>Entradas que valem para todos os usuários do PC só mudam no modo completo (Administrador).</Note>}
    </>
  )
}

function Row({ i, busy, onSet }: { i: StartupItem; busy: boolean; onSet: (on: boolean) => void }) {
  const s = SOURCES[i.source]
  const { path } = i
  return (
    <Tr className={cn(!i.enabled && 'text-mute')}>
      <Td className="w-full max-w-0">
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
          <span className="max-w-full truncate font-medium">{i.name}</span>
          {i.missing && (
            <Badge tone="warn" tip="O programa não está mais no disco. Pode desativar sem perder nada.">
              Programa removido
            </Badge>
          )}
          {i.changed && (
            <Badge icon={Undo2} tip="Alterado pelo alkaline. Use o interruptor, ou a página Restaurar, para voltar.">
              Alterado aqui
            </Badge>
          )}
        </div>
        <div className="truncate text-[12.5px] text-mute" data-tip={i.command}>
          {[i.publisher, i.command].filter(Boolean).join(' · ')}
        </div>
      </Td>
      <Td className="whitespace-nowrap">
        <span className="flex items-center gap-2 text-mute" data-tip={s.tip}>
          <s.icon size={14} strokeWidth={1.8} aria-hidden />
          {s.label}
          {i.machine && ', todos os usuários'}
        </span>
      </Td>
      <Td right className="whitespace-nowrap">
        {i.impact ? (
          <span className={cn(i.impact.level === 'high' && i.enabled && 'text-warn')} data-tip={`${num(i.impact.cpuMs)} ms de CPU e ${size(i.impact.diskBytes)} de disco na última inicialização`}>
            {IMPACT[i.impact.level]}
          </span>
        ) : (
          <span className="text-mute">—</span>
        )}
      </Td>
      <Td right>
        <span className="inline-flex items-center justify-end gap-2">
          {path && !i.missing && path.includes('\\') && <IconButton icon={FolderOpen} label={`Abrir a pasta de ${i.name}`} onClick={() => void api('app.reveal', { target: path }).catch(fail)} />}
          <Toggle label={`${i.name} abre com o Windows`} checked={i.enabled} disabled={busy} onChange={onSet} />
        </span>
      </Td>
    </Tr>
  )
}
