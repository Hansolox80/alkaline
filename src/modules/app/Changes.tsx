import { History, ShieldPlus, Undo2 } from 'lucide-react'
import { useState } from 'react'
import { Badge, Button, Card, Empty, Note, Page, Resolve, ask } from '@/components/ui'
import { loadApp, openExternal, useApp } from '@/lib/app'
import { fail } from '@/lib/fail'
import { dateTime, plural } from '@/lib/format'
import { api, errorText, useApi } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import { toast } from '@/lib/toast'
import type { ChangeEntry, RestorePoints } from '@/types/ipc'

/** Nome de cada módulo como a pessoa o conhece na interface. */
const MODULES: Record<string, string> = {
  overview: 'Auditoria de Saúde',
  assistant: 'PC novo',
  optimizer: 'Otimizador',
  startup: 'Inicialização',
  usbcom: 'USB e COM',
  tuning: 'Limite da GPU',
  eco: 'Modo Eco',
  fans: 'Ventoinhas',
  profiles: 'Perfis de jogo',
  drivers: 'Drivers',
  remote: 'Painel remoto',
  autostart: 'Abrir com o Windows',
  app: 'alkaline',
}

export default function Changes() {
  const q = useApi('app.changes')
  const lost = useApp()?.lostHistory
  const [busy, setBusy] = useState<number | 'all' | null>(null)
  const list = q.data ?? []
  const active = list.filter((c) => c.status !== 'reverted')

  const after = async () => {
    setBusy(null)
    await Promise.all([q.refresh(), loadApp()])
  }

  const revert = async (c: ChangeEntry) => {
    setBusy(c.id)
    try {
      await api('app.revert', { id: c.id })
      toast.ok(c.needsReboot ? 'Valor original restaurado. Reinicie o PC para concluir.' : 'Valor original restaurado.')
    } catch (e) {
      fail(e)
    }
    await after()
  }

  const revertAll = async () => {
    const ok = await ask({
      title: 'Restaurar o estado original?',
      body: `${plural(active.length, 'alteração volta', 'alterações voltam')} ao valor que existia antes do alkaline, da mais recente para a mais antiga.`,
      confirm: 'Restaurar tudo',
    })
    if (!ok) return
    setBusy('all')
    try {
      const r = await api('app.revertAll')
      if (r.errors.length) toast.error(`${plural(r.count, 'item restaurado', 'itens restaurados')}. Falhou: ${r.errors.join('; ')}`)
      else toast.ok(`${plural(r.count, 'item restaurado', 'itens restaurados')}.`)
    } catch (e) {
      toast.error(errorText(e))
    }
    await after()
  }

  return (
    <Page
      title="Restaurar"
      subtitle="Tudo que o alkaline alterou no Windows, com o valor original guardado antes de cada mudança"
      action={
        <Button variant="primary" icon={Undo2} busy={busy === 'all'} disabled={!active.length || busy !== null} onClick={() => void revertAll()}>
          Restaurar Estado Original
        </Button>
      }
    >
      {lost && (
        <Note
          tone="warn"
          action={
            <Button size="sm" onClick={() => void api('app.reveal', { target: lost }).catch((e) => toast.error(errorText(e)))}>
              Mostrar arquivo
            </Button>
          }
        >
          O histórico anterior estava danificado e não pôde ser lido. O alkaline guardou uma cópia dele e começou outro.
        </Note>
      )}
      <Resolve q={q}>
        {() =>
          list.length === 0 ? (
            <Card>
              <Empty icon={History} title="Nenhuma alteração até agora">
                Quando você aplicar um ajuste, ele aparece aqui com um botão para desfazer.
              </Empty>
            </Card>
          ) : (
            <Card title={active.length ? plural(active.length, 'alteração ativa', 'alterações ativas') : 'Nenhuma alteração ativa'}>
              <ul>
                {list.map((c) => (
                  <li key={c.id} className="flex items-center gap-4 border-b border-line-soft py-3 last:border-0 last:pb-0">
                    <div className="min-w-0 flex-1">
                      <div className="font-medium">{c.title}</div>
                      <div className="num truncate text-[13px] text-mute" data-tip={c.target}>
                        {MODULES[c.module] ?? c.module} · {dateTime(c.ts)}
                      </div>
                    </div>
                    {c.status === 'reverted' ? (
                      <Badge>Desfeita{c.revertedTs ? ` em ${dateTime(c.revertedTs)}` : ''}</Badge>
                    ) : (
                      <>
                        {c.status === 'pending' && (
                          <Badge tone="warn" tip="O alkaline foi interrompido durante esta alteração. Desfazer garante o valor original.">
                            Incompleta
                          </Badge>
                        )}
                        <Button size="sm" icon={Undo2} busy={busy === c.id} disabled={busy !== null} onClick={() => void revert(c)}>
                          Desfazer
                        </Button>
                      </>
                    )}
                  </li>
                ))}
              </ul>
            </Card>
          )
        }
      </Resolve>
      <RestorePointsCard />
      <Note>O histórico fica em rollback_history.json, na pasta de dados do alkaline. Apagar esse arquivo impede o desfazer.</Note>
    </Page>
  )
}

/** Pontos de Restauração do próprio Windows: uma rede de segurança a mais, para o sistema inteiro. */
function RestorePointsCard() {
  const elevated = useApp()?.elevated ?? false
  const q = useApi('app.restorePoints', undefined, { enabled: elevated })
  const [busy, setBusy] = useState(false)
  const create = async () => {
    setBusy(true)
    try {
      const p = await api('app.createRestorePoint', { name: 'alkaline' })
      toast.ok(`Ponto de restauração "${p.name}" criado.`)
    } catch (e) {
      toast.error(errorText(e))
    }
    await q.refresh()
    setBusy(false)
  }
  return (
    <Card
      title="Pontos de Restauração do Windows"
      subtitle="Guardam o Registro, os drivers e os arquivos do sistema. Úteis antes de trocar drivers ou aplicar muitos ajustes."
      action={
        elevated ? (
          <Button icon={ShieldPlus} busy={busy} onClick={() => void create()}>
            {busy ? 'Criando, leva até um minuto' : 'Criar ponto de restauração'}
          </Button>
        ) : (
          <Button icon={ShieldPlus} onClick={() => void elevate()}>
            Reiniciar como Admin para criar
          </Button>
        )
      }
    >
      {elevated ? (
        <Resolve q={q} loading="Lendo os pontos de restauração">
          {(d) => <Points d={d} />}
        </Resolve>
      ) : (
        <p className="text-[13.5px] text-mute">O Windows só deixa um Administrador ver e criar pontos de restauração.</p>
      )}
    </Card>
  )
}

function Points({ d }: { d: RestorePoints }) {
  if (d.enabled === false) {
    return (
      <Note
        tone="warn"
        action={
          <Button size="sm" onClick={() => void openExternal('SystemPropertiesProtection.exe')}>
            Abrir Proteção do Sistema
          </Button>
        }
      >
        A Proteção do Sistema está desligada, então o Windows não cria pontos de restauração.
      </Note>
    )
  }
  if (!d.points.length) return <p className="text-[13.5px] text-mute">Nenhum ponto de restauração guardado.</p>
  return (
    <ul>
      {d.points.slice(0, 6).map((p) => (
        <li key={p.id} className="flex items-center justify-between gap-4 border-b border-line-soft py-2.5 last:border-0 last:pb-0">
          <span className="truncate">{p.name || 'Sem nome'}</span>
          <span className="num shrink-0 text-[13px] text-mute">{p.ts ? dateTime(p.ts) : 'Data não informada'}</span>
        </li>
      ))}
    </ul>
  )
}
