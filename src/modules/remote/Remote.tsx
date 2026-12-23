import { Copy, KeyRound, LocateFixed, PictureInPicture2, ShieldAlert, Smartphone } from 'lucide-react'
import { useState } from 'react'
import { Badge, Button, Card, IconButton, Note, NumberInput, Page, Resolve, Segmented, Select, SettingRow, Slider, Toggle } from '@/components/ui'
import { useApp } from '@/lib/app'
import { fail } from '@/lib/fail'
import { num, pct, plural, time } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import { toast } from '@/lib/toast'
import type { RemoteStatus, WidgetStatus } from '@/types/ipc'

export default function RemotePage() {
  const remote = useApi('remote.status', undefined, { every: 1500 })
  const widget = useApi('widget.status', undefined, { every: 1500 })
  return (
    <Page title="Painel remoto" subtitle="O PC em outra tela: no celular, em um mini-widget ou em um display externo">
      <div className="grid items-start gap-5 xl:grid-cols-[minmax(0,1.2fr)_minmax(0,1fr)]">
        <Resolve q={remote}>{(s) => <Phone s={s.phone} run={runner(remote.refresh)} />}</Resolve>
        <div className="flex min-w-0 flex-col gap-5">
          <Resolve q={widget}>{(s) => <Widget s={s} run={runner(widget.refresh)} />}</Resolve>
          {remote.data && <Display s={remote.data.display} run={runner(remote.refresh)} />}
        </div>
      </div>
    </Page>
  )
}

/** Executa um comando e atualiza a tela. A consulta descarta respostas mais antigas que a mudança. */
type Run = (work: () => Promise<unknown>, done?: string) => Promise<void>

const runner =
  (refresh: () => Promise<void>): Run =>
  async (work, done) => {
    try {
      await work()
      if (done) toast.ok(done)
    } catch (e) {
      fail(e)
    }
    await refresh()
  }

function Phone({ s, run }: { s: RemoteStatus['phone']; run: Run }) {
  const [busy, setBusy] = useState(false)
  const [chosen, setChosen] = useState('')
  const a = s.addresses.find((x) => x.name === chosen) ?? s.addresses[0]
  const turn = async (on: boolean) => {
    setBusy(true)
    await run(() => api('remote.enable', { on }))
    setBusy(false)
  }
  const copy = async (url: string) => {
    await navigator.clipboard.writeText(url)
    toast.ok('Endereço copiado. Quem tiver este endereço vê o painel.')
  }
  return (
    <Card title="No celular" subtitle="Uma página com CPU, GPU, RAM, rede e FPS. Ela só mostra: o celular não altera nada no PC." action={<Toggle label="Painel no celular" checked={s.on} disabled={busy} onChange={(on) => void turn(on)} />}>
      {s.on && !a && <Note tone="warn">Este PC não está em uma rede local agora. Conecte-o ao Wi-Fi ou ao roteador.</Note>}
      {s.on && a && (
        <>
          <Firewall state={s.firewall} run={run} />
          <div className="mt-4 flex flex-wrap items-start gap-6">
            {a.qr && (
              // Fundo branco nos dois temas: muitas câmeras não leem um código invertido.
              <svg viewBox={`-4 -4 ${a.qr.size + 8} ${a.qr.size + 8}`} className="size-52 shrink-0 rounded-xl border border-line" role="img" aria-label="QR Code do painel" shapeRendering="crispEdges">
                <rect x={-4} y={-4} width={a.qr.size + 8} height={a.qr.size + 8} fill="#fff" />
                <path d={a.qr.path} fill="#000" />
              </svg>
            )}
            <div className="min-w-56 flex-1">
              <ol className="flex list-decimal flex-col gap-1.5 pl-4 marker:text-mute">
                <li>Conecte o celular à mesma rede do PC.</li>
                <li>Aponte a câmera para o código e abra o link.</li>
              </ol>
              {s.addresses.length > 1 && (
                <div className="mt-4">
                  <Select label="Conexão do PC" value={a.name} onChange={setChosen} options={s.addresses.map((x) => ({ value: x.name, label: x.name }))} className="w-full" />
                </div>
              )}
              <div className="mt-4 flex items-center gap-2 text-[13px]">
                <span className="num selectable min-w-0 truncate text-mute">{a.url.split('/#')[0]}</span>
                <IconButton icon={Copy} label="Copiar o endereço com o código" onClick={() => void copy(a.url)} />
              </div>
              <div className="mt-4">
                {s.clients.length === 0 ? (
                  <p className="text-[13px] text-mute">Nenhum aparelho conectado.</p>
                ) : (
                  <ul className="flex flex-col gap-1.5 text-[13px]">
                    {s.clients.map((c) => (
                      <li key={c.id} className="flex items-center gap-2">
                        <Smartphone size={15} className="shrink-0 text-ok-2" aria-hidden />
                        <span className="font-medium">{c.device}</span>
                        <span className="num truncate text-mute">
                          {c.ip}, desde {time(c.since)}
                        </span>
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            </div>
          </div>
        </>
      )}
      <div className="mt-4 border-t border-line-soft pt-1">
        <SettingRow title="Ligar junto com o alkaline" hint="Sem isto, o painel volta desligado na próxima vez.">
          <Toggle label="Ligar o painel junto com o alkaline" checked={s.restoreOnStart} onChange={(on) => void run(() => api('remote.config', { restoreOnStart: on }))} />
        </SettingRow>
        <SettingRow title="Porta" hint="Mude só se outro programa já usa esta.">
          <NumberInput label="Porta do painel" min={1024} max={65535} value={s.port} onCommit={(port) => void run(() => api('remote.config', { port }))} />
        </SettingRow>
        {s.on && (
          <SettingRow title="Trocar o código" hint="Desconecta os aparelhos atuais. Eles precisam ler o novo QR Code.">
            <Button size="sm" icon={KeyRound} onClick={() => void run(() => api('remote.renew'), 'Código trocado.')}>
              Trocar
            </Button>
          </SettingRow>
        )}
      </div>
    </Card>
  )
}

function Firewall({ state, run }: { state: RemoteStatus['phone']['firewall']; run: Run }) {
  const elevated = useApp()?.elevated ?? false
  if (state !== 'blocked' && state !== 'ask') return null
  return (
    <Note
      icon={ShieldAlert}
      tone={state === 'blocked' ? 'warn' : 'neutral'}
      action={
        elevated ? (
          <Button size="sm" onClick={() => void run(() => api('remote.allow'), 'Liberado só para a rede local. Dá para desfazer em Restaurar.')}>
            Liberar
          </Button>
        ) : (
          <Button size="sm" onClick={() => void elevate()}>
            Reiniciar como Admin
          </Button>
        )
      }
    >
      {state === 'blocked' ? 'O Firewall do Windows está bloqueando o alkaline nesta rede. O celular não consegue abrir a página.' : 'O Firewall do Windows ainda não tem uma regra para o alkaline. Se ele perguntar, escolha Permitir.'}
    </Note>
  )
}

const SIZES: { value: WidgetStatus['size']; label: string }[] = [
  { value: 'small', label: 'Pequeno' },
  { value: 'medium', label: 'Médio' },
  { value: 'large', label: 'Grande' },
]

function Widget({ s, run }: { s: WidgetStatus; run: Run }) {
  const [opacity, setOpacity] = useState<number | null>(null)
  const shown = opacity ?? Math.round(s.opacity * 100)
  const set = (args: Parameters<typeof api<'widget.config'>>[1]) => run(() => api('widget.config', args))
  const only = async () => {
    await run(() => api('widget.enable', { on: true }))
    await api('app.window', { action: 'tray' }).catch(fail)
  }
  return (
    <Card title="Mini-widget" subtitle="Painel translúcido na área de trabalho com CPU, GPU, RAM e rede." action={<Toggle label="Mini-widget" checked={s.on} onChange={(on) => void run(() => api('widget.enable', { on }))} />}>
      <SettingRow title="Tamanho">
        <Segmented label="Tamanho do mini-widget" options={SIZES} value={s.size} onChange={(size) => void set({ size })} />
      </SettingRow>
      <SettingRow title="Opacidade do fundo">
        <div className="flex w-52 items-center gap-3">
          <Slider
            label="Opacidade do fundo"
            min={30}
            max={100}
            value={shown}
            onChange={(v) => {
              setOpacity(v)
              void set({ opacity: v / 100 })
            }}
            onCommit={() => setOpacity(null)}
          />
          <span className="num w-10 text-right text-[13px]">{pct(shown)}</span>
        </div>
      </SettingRow>
      <SettingRow title="Sempre por cima" hint="Some enquanto um jogo ou vídeo estiver em tela cheia.">
        <Toggle label="Mini-widget sempre por cima" checked={s.alwaysOnTop} onChange={(alwaysOnTop) => void set({ alwaysOnTop })} />
      </SettingRow>
      <SettingRow title="Abrir junto com o alkaline">
        <Toggle label="Abrir o mini-widget junto com o alkaline" checked={s.restoreOnStart} onChange={(restoreOnStart) => void set({ restoreOnStart })} />
      </SettingRow>
      <div className="mt-3 flex flex-wrap items-center gap-2">
        <Button size="sm" icon={PictureInPicture2} onClick={() => void only()}>
          Ficar só com o mini-widget
        </Button>
        {s.on && (
          <Button size="sm" variant="ghost" icon={LocateFixed} onClick={() => void set({ recenter: true })}>
            Voltar ao canto
          </Button>
        )}
      </div>
      <p className="mt-3 text-[13px] text-mute">Arraste para mover. Clique duplo abre o alkaline, e o botão direito mostra as opções.</p>
    </Card>
  )
}

/** Chaves da linha enviada ao display, na ordem em que saem. */
const KEYS: [string, string][] = [
  ['c, ct', 'CPU: uso em % e temperatura em °C'],
  ['g, gt', 'GPU: uso em % e temperatura em °C'],
  ['r, v', 'RAM e VRAM em uso, em %'],
  ['d, u', 'Rede em KB/s: recebendo e enviando'],
  ['f', 'FPS do jogo aberto (só com Admin)'],
]

function Display({ s, run }: { s: RemoteStatus['display']; run: Run }) {
  const set = (args: Parameters<typeof api<'remote.display'>>[1]) => void run(() => api('remote.display', args))
  // Uma porta escolhida antes continua na lista mesmo com o cabo fora.
  const ports = s.port && !s.ports.some((p) => p.name === s.port) ? [...s.ports, { name: s.port, label: 'desconectada' }] : s.ports
  const live = s.live
  return (
    <Card
      title="Display na porta serial"
      subtitle="Envia uma linha de JSON por segundo para um display OLED ou LCD com Arduino, ESP32 ou similar."
      action={<Toggle label="Display na porta serial" checked={live !== null} disabled={!live && !s.port} onChange={(on) => set({ on })} />}
    >
      {ports.length === 0 ? (
        <p className="text-[13px] text-mute">Nenhuma porta COM neste PC. Conecte o aparelho pelo USB.</p>
      ) : (
        <SettingRow title="Porta e velocidade" hint="Use a mesma velocidade do programa gravado no aparelho.">
          <div className="flex flex-wrap justify-end gap-2">
            <Select label="Porta COM" value={s.port} onChange={(port) => port && set({ port })} options={[...(s.port ? [] : [{ value: '', label: 'Escolher' }]), ...ports.map((p) => ({ value: p.name, label: p.label ? `${p.name}, ${p.label}` : p.name }))]} className="max-w-56" />
            <Select label="Velocidade em bauds" value={s.baud} onChange={(baud) => set({ baud })} options={s.bauds.map((b) => ({ value: b, label: num(b) }))} />
          </div>
        </SettingRow>
      )}
      <SettingRow title="Ligar junto com o alkaline">
        <Toggle label="Ligar o display junto com o alkaline" checked={s.restoreOnStart} onChange={(restoreOnStart) => set({ restoreOnStart })} />
      </SettingRow>
      {live && (
        <div className="mt-3">
          {live.error ? (
            <Note tone="warn">{live.error} O alkaline tenta de novo a cada 3 segundos.</Note>
          ) : (
            <>
              <div className="mb-2 flex items-center gap-2.5 text-[13px]">
                <Badge tone={live.connected ? 'ok' : 'neutral'}>{live.connected ? 'Enviando' : 'Abrindo a porta'}</Badge>
                {live.sent > 0 && <span className="num text-mute">{plural(live.sent, 'linha enviada', 'linhas enviadas')}</span>}
              </div>
              {live.last && <code className="selectable block overflow-x-auto rounded-lg border border-line bg-track px-3 py-2 font-mono text-[12px] whitespace-nowrap">{live.last}</code>}
            </>
          )}
        </div>
      )}
      <dl className="mt-4 grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1 border-t border-line-soft pt-3 text-[13px]">
        {KEYS.map(([k, v]) => (
          <div key={k} className="contents">
            <dt className="font-mono text-[12.5px]">{k}</dt>
            <dd className="text-mute">{v}</dd>
          </div>
        ))}
      </dl>
      <p className="mt-2 text-[13px] text-mute">Sem leitura, o valor vai como null. Cada linha termina com uma quebra de linha.</p>
    </Card>
  )
}
