import { FolderOpen, Power, TriangleAlert } from 'lucide-react'
import { useState } from 'react'
import { Button, Card, KV, Loading, Note, Page, Segmented, SettingRow, Toggle, ask } from '@/components/ui'
import { setConfig, toggleTheme, useApp } from '@/lib/app'
import { fail } from '@/lib/fail'
import { api, errorText, useApi } from '@/lib/ipc'
import { useTheme } from '@/lib/theme'
import { toast } from '@/lib/toast'
import type { Autostart } from '@/types/ipc'

const INTERVALS = [
  { value: 500, label: '0,5 s' },
  { value: 1000, label: '1 s' },
  { value: 2000, label: '2 s' },
  { value: 5000, label: '5 s' },
]

export default function Settings() {
  const app = useApp()
  const theme = useTheme()
  if (!app) return <Loading />
  const c = app.config
  return (
    <Page title="Configurações" subtitle="Tudo fica salvo só neste computador">
      <Card title="Aparência">
        <SettingRow title="Tema">
          <Segmented
            label="Tema"
            options={[
              { value: 'dark', label: 'Escuro' },
              { value: 'light', label: 'Claro' },
            ]}
            value={theme}
            onChange={(v) => v !== theme && void toggleTheme()}
          />
        </SettingRow>
      </Card>

      <Card title="Janela e bandeja">
        <SettingRow title="Fechar para a bandeja" hint="O botão X esconde a janela e mantém a Caixa-Preta gravando. Na bandeja o alkaline usa o mínimo de memória.">
          <Toggle label="Fechar para a bandeja" checked={c.closeToTray} onChange={(v) => void setConfig({ closeToTray: v })} />
        </SettingRow>
        <WithWindows elevated={app.elevated} />
        <SettingRow title="Abrir minimizado" hint="Ao iniciar, o alkaline vai direto para a bandeja.">
          <Toggle label="Abrir minimizado" checked={c.startMinimized} onChange={(v) => void setConfig({ startMinimized: v })} />
        </SettingRow>
      </Card>

      <Card title="Telemetria">
        <SettingRow title="Intervalo de leitura" hint="Intervalos maiores gastam menos CPU. O histórico da Caixa-Preta segue o mesmo ritmo.">
          <Segmented label="Intervalo de leitura" options={INTERVALS} value={c.intervalMs} onChange={(v) => void setConfig({ intervalMs: v })} />
        </SettingRow>
        <SettingRow title="Ler a GPU dedicada em repouso" hint="Em notebooks, a leitura acorda a placa e gasta bateria. Desligado, o alkaline espera ela acordar por conta própria.">
          <Toggle label="Ler a GPU dedicada em repouso" checked={c.wakeDgpu} onChange={(v) => void setConfig({ wakeDgpu: v })} />
        </SettingRow>
      </Card>

      <Card title="Sobre">
        <KV
          rows={[
            ['Versão', app.version],
            ['Modo', app.elevated ? 'Completo (Administrador)' : 'Padrão'],
            ['WebView2', app.webview],
            ['Pasta de dados', app.dataDir],
          ]}
        />
        <p className="mt-4 text-[13px] text-mute">
          O alkaline não envia nada para a internet. Os testes de rede e a busca por drivers só se conectam quando você clica neles.
        </p>
        {app.errorLog && (
          <div className="mt-4">
            <Note
              tone="warn"
              action={
                <Button size="sm" onClick={() => void api('app.reveal', { target: app.errorLog! }).catch((e) => toast.error(errorText(e)))}>
                  Mostrar arquivo
                </Button>
              }
            >
              O alkaline registrou uma falha interna. Os detalhes ficam só neste PC, em erros.log.
            </Note>
          </div>
        )}
        <div className="mt-4 flex gap-2">
          <Button icon={FolderOpen} onClick={() => void api('app.reveal', { target: app.dataDir }).catch((e) => toast.error(errorText(e)))}>
            Abrir pasta de dados
          </Button>
          <Button
            icon={Power}
            onClick={async () => {
              const ok = await ask({ title: 'Encerrar o alkaline?', body: 'A gravação da Caixa-Preta para até você abrir de novo.', confirm: 'Encerrar' })
              if (ok) void api('app.window', { action: 'quit' }).catch((e) => toast.error(errorText(e)))
            }}
          >
            Encerrar por completo
          </Button>
        </div>
      </Card>
    </Page>
  )
}

/** Abrir com o Windows. O modo completo usa uma tarefa agendada, que não mostra o aviso de Administrador a cada partida. */
function WithWindows({ elevated }: { elevated: boolean }) {
  const q = useApi('app.autostart')
  const [busy, setBusy] = useState(false)
  const mode = q.data?.mode
  const set = async (m: Autostart['mode']) => {
    if (m === mode && !q.data?.moved) return
    setBusy(true)
    try {
      await api('app.setAutostart', { mode: m })
    } catch (e) {
      fail(e)
    }
    await q.refresh()
    setBusy(false)
  }
  return (
    <>
      <SettingRow title="Abrir com o Windows" hint="Vai direto para a bandeja. Em modo completo, limites da GPU, curvas de ventoinha e temperaturas funcionam desde a partida.">
        <Segmented
          label="Abrir com o Windows"
          value={mode ?? 'off'}
          onChange={(m) => void set(m)}
          options={[
            { value: 'off', label: 'Não', disabled: busy },
            { value: 'normal', label: 'Normal', disabled: busy },
            { value: 'full', label: 'Modo completo', disabled: busy, ...(elevated ? {} : { tip: 'Para escolher, abra o alkaline como Administrador uma vez.' }) },
          ]}
        />
      </SettingRow>
      {q.data?.moved && (
        <div className="py-3">
          <Note
            tone="warn"
            icon={TriangleAlert}
            action={
              <Button size="sm" busy={busy} onClick={() => void set(q.data!.mode)}>
                Corrigir
              </Button>
            }
          >
            O alkaline mudou de pasta depois que esta opção foi ligada, e o Windows não o encontra mais ao iniciar.
          </Note>
        </div>
      )}
    </>
  )
}
