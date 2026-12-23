import { BrushCleaning, FolderOpen, RefreshCw, Square } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { ask, Badge, Button, Card, Checkbox, cn, Empty, ErrorNote, IconButton, Loading, Note, Page, Stat } from '@/components/ui'
import { fail } from '@/lib/fail'
import { num, plural, size } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import type { CleanerStatus, CleanItem } from '@/types/ipc'

const GROUPS: { id: CleanItem['group']; title: string; hint: string }[] = [
  { id: 'shaders', title: 'Caches de shaders', hint: 'Efeitos gráficos já compilados. Limpar ajuda quando um jogo tem falhas visuais ou engasga depois de trocar o driver.' },
  { id: 'temp', title: 'Arquivos temporários', hint: 'Restos que instaladores e programas deixam para trás.' },
  { id: 'update', title: 'Windows Update', hint: 'Pacotes de atualizações que já foram instaladas ou substituídas.' },
]

export default function CleanerPage() {
  const [active, setActive] = useState(true)
  const q = useApi('cleaner.status', undefined, { every: active ? 400 : undefined })
  const s = q.data
  const running = s?.running ?? false
  if (s && running !== active) setActive(running)
  const [off, setOff] = useState<ReadonlySet<string>>(new Set())
  const { refresh } = q

  const scan = async () => {
    await api('cleaner.start').catch(fail)
    await refresh()
  }
  // A primeira medição é automática: só lê tamanhos.
  const started = useRef(false)
  useEffect(() => {
    if (!s || started.current) return
    started.current = true
    if (!s.scanned && !s.running) void api('cleaner.start').then(refresh, fail)
  }, [s, refresh])

  const items = s?.items ?? []
  const open = items.filter((i) => !i.needsAdmin && i.bytes > 0)
  const chosen = open.filter((i) => !off.has(i.id))
  const total = chosen.reduce((t, i) => t + i.bytes, 0)
  const clean = async () => {
    const ok = await ask({
      title: `Liberar até ${size(total)}?`,
      body: `Serão apagados ${plural(chosen.reduce((t, i) => t + i.files, 0), 'arquivo', 'arquivos')} de: ${chosen.map((i) => i.title).join(', ')}. São arquivos que o Windows e os jogos recriam sozinhos, então não há como desfazer. O que estiver em uso fica no lugar.`,
      confirm: 'Limpar',
    })
    if (!ok) return
    await api('cleaner.clean', { ids: chosen.map((i) => i.id) }).catch(fail)
    await refresh()
  }
  return (
    <Page
      title="Limpador"
      subtitle="Calcula antes quanto espaço volta e só apaga depois da sua confirmação"
      action={
        running ? (
          <Button icon={Square} onClick={() => void api('cleaner.stop').then(refresh, fail)}>
            Parar
          </Button>
        ) : (
          <Button icon={RefreshCw} disabled={!s} onClick={() => void scan()}>
            Calcular de novo
          </Button>
        )
      }
    >
      {!s ? (
        <Card>{q.error ? <ErrorNote error={q.error} onRetry={() => void refresh()} /> : <Loading />}</Card>
      ) : (
        <>
          <Card>
            <div className="flex flex-wrap items-center justify-between gap-6">
              <div>
                <div className="text-[13px] text-mute">{running ? (s.phase === 'clean' ? 'Limpando' : 'Calculando') : 'Dá para liberar agora'}</div>
                <div className="num mt-1 text-[34px] leading-10 font-semibold">{s.scanned ? size(total) : '—'}</div>
                <div className="mt-1 text-[13px] text-mute">{running ? (s.current ?? 'Procurando pastas') : s.scanned ? `${plural(chosen.length, 'item escolhido', 'itens escolhidos')} de ${num(open.length)}` : 'Nada foi medido ainda'}</div>
              </div>
              <Button variant="primary" icon={BrushCleaning} busy={running && s.phase === 'clean'} disabled={running || !chosen.length} onClick={() => void clean()}>
                Limpar {chosen.length ? size(total) : ''}
              </Button>
            </div>
          </Card>
          {s.result && !running && <Result r={s.result} />}
          {items.some((i) => i.needsAdmin) && (
            <Note
              action={
                <Button size="sm" onClick={() => void elevate()}>
                  Reiniciar como Admin
                </Button>
              }
            >
              Os temporários do Windows e do Windows Update exigem o modo completo.
            </Note>
          )}
          {s.scanned && items.length === 0 && (
            <Card>
              <Empty title="Nenhuma pasta de cache encontrada" />
            </Card>
          )}
          {GROUPS.map((g) => {
            const list = items.filter((i) => i.group === g.id)
            return (
              list.length > 0 && (
                <Card key={g.id} title={g.title} subtitle={g.hint}>
                  <ul>
                    {list.map((i) => (
                      <Item key={i.id} i={i} checked={!i.needsAdmin && i.bytes > 0 && !off.has(i.id)} disabled={running} onChange={(on) => setOff((x) => new Set(on ? [...x].filter((y) => y !== i.id) : [...x, i.id]))} />
                    ))}
                  </ul>
                </Card>
              )
            )
          })}
        </>
      )}
    </Page>
  )
}

function Item({ i, checked, disabled, onChange }: { i: CleanItem; checked: boolean; disabled: boolean; onChange: (on: boolean) => void }) {
  const idle = i.needsAdmin || i.bytes === 0
  return (
    <li className={cn('flex items-center gap-4 border-b border-line-soft py-3 first:pt-0 last:border-0 last:pb-0', idle && 'text-mute')}>
      <Checkbox label={i.title} checked={checked} disabled={disabled || idle} onChange={onChange} />
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-2">
          <span className="font-medium">{i.title}</span>
          {i.needsAdmin && <Badge>Requer Admin</Badge>}
        </div>
        <p className="text-[13px] text-mute">{i.detail}</p>
      </div>
      <div className="num shrink-0 text-right">
        <div className="font-medium">{i.needsAdmin && i.bytes === 0 ? '—' : size(i.bytes)}</div>
        <div className="text-[12.5px] text-mute">
          {plural(i.files, 'arquivo', 'arquivos')}
          {i.recent > 0 && `, ${num(i.recent)} recentes mantidos`}
        </div>
      </div>
      <IconButton icon={FolderOpen} label={`Abrir ${i.paths[0]}`} onClick={() => void api('app.reveal', { target: i.paths[0]! }).catch(fail)} />
    </li>
  )
}

function Result({ r }: { r: NonNullable<CleanerStatus['result']> }) {
  return (
    <Card title="Última limpeza">
      <div className="grid grid-cols-2 gap-6 lg:grid-cols-4">
        <Stat label="Liberado" value={size(r.freed.bytes)} hint={plural(r.freed.files, 'arquivo apagado', 'arquivos apagados')} />
        <Stat label="Mantido no lugar" value={plural(r.freed.kept, 'arquivo', 'arquivos')} hint={r.freed.kept ? `${size(r.freed.keptBytes)} em uso por programas abertos` : 'Nada estava em uso'} />
        <Stat label="Livre na unidade do Windows" value={size(r.freeAfter)} hint={`Antes eram ${size(r.freeBefore)}`} />
        <Stat label="Maior ganho" value={r.items.length ? size(Math.max(...r.items.map((i) => i.bytes))) : '—'} hint={[...r.items].sort((a, b) => b.bytes - a.bytes)[0]?.title} />
      </div>
    </Card>
  )
}
