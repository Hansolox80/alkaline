import { Lock, RotateCcw, Sparkles, Undo2 } from 'lucide-react'
import { useRef, useState } from 'react'
import { ApplyDialog } from '@/components/ApplyDialog'
import { Badge, Button, Card, cn, Empty, IconButton, Meter, Page, Resolve, SearchInput, Segmented, Toggle } from '@/components/ui'
import { useApp } from '@/lib/app'
import { fail } from '@/lib/fail'
import { dateTime, fold, mem, num, pct, plural } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import { toast } from '@/lib/toast'
import type { BackgroundApps, RunningApp, TweakRow } from '@/types/ipc'

export default function OptimizerPage() {
  const q = useApi('optimizer.status', undefined, { every: 5000 })
  const [batch, setBatch] = useState(false)
  const elevated = useApp()?.elevated ?? false
  const todo = (q.data ?? []).filter((t) => t.on === false && (elevated || !t.needsAdmin))

  const apply = async (list: TweakRow[], on: boolean) => {
    const r = await api('optimizer.set', { tweaks: list.map((t) => t.id), on })
    await q.refresh()
    if (r.failed.length) toast.error(r.failed.map((f) => `${f.title}: ${f.message}`).join(' '))
    else if (r.needsReboot) toast.info('Pronto. Reinicie o Windows para o HAGS valer.')
    else if (list.length > 1) toast.ok(`${plural(r.changed, 'ajuste aplicado', 'ajustes aplicados')}.`)
  }
  return (
    <Page
      title="Otimizador do Windows"
      subtitle="Ajustes para jogos e programas em segundo plano, com o valor original guardado antes de cada mudança"
      action={
        <Button variant="primary" icon={Sparkles} disabled={!todo.length} onClick={() => setBatch(true)}>
          {q.data && !todo.length ? 'Tudo aplicado' : 'Aplicar recomendados'}
        </Button>
      }
    >
      <Card title="Ajustes para jogos">
        <Resolve q={q} loading="Lendo o estado do Windows">
          {(rows) => (
            <ul>
              {rows.map((t) => (
                <Tweak key={t.id} t={t} locked={t.needsAdmin && !elevated} onSet={(on) => apply([t], on).catch(fail)} onUndone={q.refresh} />
              ))}
            </ul>
          )}
        </Resolve>
      </Card>
      <Background />
      {batch && (
        <ApplyDialog
          title="Aplicar os ajustes recomendados"
          confirm="Aplicar"
          items={todo.map((t) => ({ title: t.title, hint: t.needsReboot ? `${t.detail} Vale depois de reiniciar o Windows.` : t.detail }))}
          note={!elevated && q.data?.some((t) => t.on === false && t.needsAdmin) ? 'O HAGS fica de fora: ele exige o modo completo.' : undefined}
          onApply={() => apply(todo, true)}
          onClose={() => setBatch(false)}
        />
      )}
    </Page>
  )
}

function Tweak({ t, locked, onSet, onUndone }: { t: TweakRow; locked: boolean; onSet: (on: boolean) => Promise<void>; onUndone: () => Promise<void> }) {
  const [busy, setBusy] = useState(false)
  const run = async (f: () => Promise<unknown>) => {
    setBusy(true)
    await f().catch(fail)
    setBusy(false)
  }
  return (
    <li className="flex items-center gap-5 border-b border-line-soft py-3.5 first:pt-0 last:border-0 last:pb-0">
      <div className="min-w-0 flex-1">
        <div className="flex flex-wrap items-center gap-2">
          <span className="font-medium">{t.title}</span>
          {t.pending && <Badge tone="warn">Falta reiniciar o Windows</Badge>}
          {t.changed !== null && <Badge tip={`Alterado pelo alkaline em ${dateTime(t.changed)}`}>Alterado aqui</Badge>}
        </div>
        <p className="mt-0.5 text-[13px] text-mute">{t.on === null ? t.reason : t.detail}</p>
      </div>
      {t.changed !== null && !locked && <IconButton icon={Undo2} label="Voltar ao que era antes do alkaline" disabled={busy} onClick={() => void run(() => api('optimizer.undo', { tweak: t.id }).then(onUndone))} />}
      {locked && t.on !== null ? (
        <button type="button" data-tip="Exige o modo completo. Clique para reabrir como Administrador." onClick={() => void elevate()} className="flex items-center gap-1.5 text-[13px] text-mute hover:text-ink">
          <Lock size={13} aria-hidden />
          {t.on ? 'Ligado' : 'Desligado'}
        </button>
      ) : (
        <Toggle label={t.title} checked={t.on ?? false} disabled={busy || t.on === null} onChange={(on) => void run(() => onSet(on))} />
      )}
    </li>
  )
}

/* ───────────── Programas em segundo plano ───────────── */

type Row = RunningApp & { loses: string | null; open: boolean }

/** Fechar um programa menor que isto não faz diferença. */
const SMALL = 8 * 1024 * 1024

function Background() {
  const [scope, setScope] = useState<'hidden' | 'all'>('hidden')
  const [text, setText] = useState('')
  const q = useApi('optimizer.apps', undefined, { every: 4000 })
  return (
    <Card
      title="Programas em segundo plano"
      subtitle="Desligar um programa pede para ele fechar. Se houver algo para salvar, ele continua aberto. Partes do Windows, drivers, antivírus e anti-cheats não aparecem aqui."
      action={q.data && <Memory ram={q.data.ram} />}
    >
      <div className="mb-3 flex flex-wrap items-center gap-3">
        <SearchInput className="w-56" value={text} onChange={setText} placeholder="Buscar programa" />
        <Segmented
          label="Quais programas"
          value={scope}
          onChange={setScope}
          options={[
            { value: 'hidden', label: 'Sem janela aberta' },
            { value: 'all', label: 'Todos' },
          ]}
        />
        {q.data && q.data.closed.length > 0 && (
          <Button className="ml-auto" icon={RotateCcw} onClick={() => void reopen([]).then(q.refresh)}>
            Reabrir {plural(q.data.closed.length, 'programa', 'programas')}
          </Button>
        )}
      </div>
      <Resolve q={q} loading="Procurando programas abertos">
        {(d) => <Programs d={d} all={scope === 'all'} text={text} onChange={q.refresh} />}
      </Resolve>
      <p className="mt-4 text-[13px] text-mute">O Windows já usa a memória livre como cache e a devolve quando um jogo precisa. Por isso o alkaline fecha programas que ocupam memória de verdade, em vez de esvaziar o cache, o que só deixaria o PC mais lento.</p>
    </Card>
  )
}

function Memory({ ram }: { ram: BackgroundApps['ram'] }) {
  const used = (ram.used / ram.total) * 100
  return (
    <div className="w-52">
      <div className="num mb-1.5 flex justify-between text-[13px]">
        <span className="text-mute">RAM em uso</span>
        <span>
          {num(ram.used / 1024 ** 3, 1)} de {num(ram.total / 1024 ** 3, 1)} GB
        </span>
      </div>
      <Meter value={used} label={`RAM em uso: ${pct(used)}`} />
    </div>
  )
}

const reopen = async (apps: string[]) => {
  try {
    const failed = await api('optimizer.reopen', { apps })
    if (failed.length) toast.error(`Não abriu: ${failed.join(', ')}.`)
  } catch (e) {
    fail(e)
  }
}

function Programs({ d, all, text, onChange }: { d: BackgroundApps; all: boolean; text: string; onChange: () => Promise<void> }) {
  const [busy, setBusy] = useState<string | null>(null)
  // A posição de cada programa fica fixa: a lista se atualiza sozinha e um item não pode fugir do cursor.
  const order = useRef(new Map<string, number>())
  const list: Row[] = [...d.apps.map((a) => ({ ...a, open: true })), ...d.closed.map((a) => ({ ...a, loses: null, open: false }))]
  for (const a of list) if (!order.current.has(a.exe)) order.current.set(a.exe, order.current.size)
  const search = fold(text.trim())
  const small = list.filter((a) => a.open && !a.window && a.memory < SMALL).length
  const rows = list
    .filter((a) => (search ? fold(`${a.title} ${a.exe}`).includes(search) : all || !a.open || (!a.window && a.memory >= SMALL)))
    .sort((a, b) => order.current.get(a.exe)! - order.current.get(b.exe)!)
  const set = async (a: Row, on: boolean) => {
    setBusy(a.exe)
    try {
      if (on) await reopen([a.exe])
      else {
        const r = await api('optimizer.close', { apps: [a.exe] })
        if (r.kept.length) toast.info(`${a.title} continua aberto. Veja se há algo para salvar.`)
        else toast.ok(`${a.title} fechado: ${mem(r.freed)} liberados.`)
      }
    } catch (e) {
      fail(e)
    }
    await onChange()
    setBusy(null)
  }
  if (!rows.length) return <Empty title={text ? 'Nenhum programa com este nome' : 'Nada rodando em segundo plano'}>{!all && !text && 'Programas com janela aberta aparecem em "Todos".'}</Empty>
  return (
    <>
      <ul className="grid gap-x-8 md:grid-cols-2">
        {rows.map((a) => (
          <li key={a.exe} className={cn('flex items-center gap-4 border-b border-line-soft py-2.5', !a.open && 'text-mute')}>
            <div className="min-w-0 flex-1">
              <div className="truncate font-medium" data-tip={a.path}>
                {a.title}
              </div>
              <div className="truncate text-[12.5px] text-mute">
                {a.open ? [a.exe, a.window && 'janela aberta', a.loses].filter(Boolean).join(' · ') : 'Fechado por você. Ligue para abrir de novo.'}
              </div>
            </div>
            <span className="num shrink-0 text-right">{mem(a.memory)}</span>
            <Toggle label={`${a.title} aberto`} checked={a.open} disabled={busy !== null} onChange={(on) => void set(a, on)} />
          </li>
        ))}
      </ul>
      {!all && !search && small > 0 && <p className="num mt-3 text-[13px] text-mute">Mais {plural(small, 'programa com menos de 8 MB aparece', 'programas com menos de 8 MB aparecem')} em "Todos".</p>}
    </>
  )
}
