import { History, Undo2 } from 'lucide-react'
import { useState } from 'react'
import { Badge, Button, Card, Empty, Note, Page, Resolve, ask } from '@/components/ui'
import { loadApp } from '@/lib/app'
import { dateTime, plural } from '@/lib/format'
import { api, errorCode, errorText, useApi } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import { toast } from '@/lib/toast'
import type { ChangeEntry } from '@/types/ipc'

/** Nome de cada módulo como a pessoa o conhece na interface. */
const MODULES: Record<string, string> = {
  overview: 'Auditoria de Saúde',
  assistant: 'PC novo',
  optimizer: 'Otimizador',
  startup: 'Inicialização',
  usbcom: 'USB e COM',
  tuning: 'Ajuste de GPU',
  profiles: 'Perfis de jogo',
  drivers: 'Drivers',
  app: 'alkaline',
}

export default function Changes() {
  const q = useApi('app.changes')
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
      if (errorCode(e) === 'requires_admin') toast.info(errorText(e), { label: 'Reiniciar como Admin', run: () => void elevate() })
      else toast.error(errorText(e))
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
      <Note>O histórico fica em rollback_history.json, na pasta de dados do alkaline. Apagar esse arquivo impede o desfazer.</Note>
    </Page>
  )
}
