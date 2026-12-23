import {
  AudioLines,
  Box,
  ChevronDown,
  CircuitBoard,
  Copy,
  Fan,
  FolderOpen,
  Gamepad2,
  Headphones,
  Keyboard,
  Lamp,
  Laptop,
  Lightbulb,
  MemoryStick,
  Microchip,
  Monitor,
  Mouse,
  RefreshCw,
  Trash2,
  Undo2,
  type LucideIcon,
} from 'lucide-react'
import { useState } from 'react'
import { Badge, Button, Card, cn, Empty, IconButton, Modal, Note, NumberInput, Page, Resolve, SettingRow, TextInput, Toggle } from '@/components/ui'
import { copy } from '@/lib/copy'
import { openExternal } from '@/lib/app'
import { fail } from '@/lib/fail'
import { plural, time } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { toast } from '@/lib/toast'
import type { RgbComponent, RgbEffect, RgbLook, RgbSource, RgbSourceInfo, RgbStatus } from '@/types/ipc'
import { FIRST, isAnimated, LookEditor } from './LookEditor'

const NAMES: Record<RgbSource, string> = { openrgb: 'OpenRGB', icue: 'Corsair iCUE', chroma: 'Razer Chroma' }
const SITES: Record<RgbSource, string> = { openrgb: 'https://openrgb.org', icue: 'https://www.corsair.com/icue', chroma: 'https://www.razer.com/synapse-new' }
const ABOUT: Record<RgbSource, string> = {
  openrgb: 'Gratuito, cobre placas-mãe, memórias, GPUs, fitas e periféricos de quase todas as marcas.',
  icue: 'Componentes e periféricos Corsair.',
  chroma: 'Periféricos Razer, pelo Synapse.',
}
const ICONS: Record<string, LucideIcon> = {
  motherboard: CircuitBoard,
  ram: MemoryStick,
  gpu: Microchip,
  cooler: Fan,
  case: Box,
  keyboard: Keyboard,
  keypad: Keyboard,
  mouse: Mouse,
  headset: Headphones,
  gamepad: Gamepad2,
  speaker: AudioLines,
  laptop: Laptop,
  monitor: Monitor,
  light: Lamp,
}

/** Executa um comando e mostra o novo estado. Devolve `false` se falhou ou foi cancelado. */
type Run = (work: () => Promise<RgbStatus | null>, done?: string) => Promise<boolean>

export default function RgbPage() {
  const q = useApi('rgb.status', undefined, { every: 1000 })
  const { refresh } = q
  const [busy, setBusy] = useState(false)
  const run: Run = async (work, done) => {
    try {
      const status = await work()
      // A consulta descarta respostas mais antigas que a mudança.
      await refresh()
      if (status && done) toast.ok(done)
      return status !== null
    } catch (e) {
      fail(e)
      return false
    }
  }
  const turn = async (on: boolean) => {
    setBusy(true)
    await run(() => api('rgb.enable', { on }), on ? undefined : 'Controle devolvido ao programa original.')
    setBusy(false)
  }
  return (
    <Page
      title="Iluminação RGB"
      subtitle="As cores dos componentes, pelo programa que já fala com eles"
      action={
        q.data &&
        (q.data.on ? (
          <Button icon={Undo2} busy={busy} onClick={() => void turn(false)}>
            Devolver controle ao app original
          </Button>
        ) : (
          <Button variant="primary" icon={Lightbulb} busy={busy} onClick={() => void turn(true)}>
            Ligar controle
          </Button>
        ))
      }
    >
      <Resolve q={q}>{(s) => <Body s={s} run={run} />}</Resolve>
    </Page>
  )
}

function Body({ s, run }: { s: RgbStatus; run: Run }) {
  const active = s.components.filter((c) => c.choice).length
  const missing = s.sources.every((x) => x.program === 'missing' && !x.serving)
  const rivals = s.rivals.map((r) => r.name).join(', ')
  const many = s.rivals.length > 1
  return (
    <>
      {s.held && <Note icon={Gamepad2}>Um perfil de jogo escolheu estas luzes. Quando o jogo fechar, voltam as de antes.</Note>}
      {s.rivals.length > 0 &&
        (s.components.length > 0 ? (
          <Note tone="warn">
            {rivals} {many ? 'também controlam' : 'também controla'} luzes neste PC. Se as cores piscarem, feche {many ? 'esses programas' : 'esse programa'}.
          </Note>
        ) : (
          <Note>
            {s.rivals.map((r) => `${r.name} (${r.controls})`).join(', ')} já {many ? 'controlam' : 'controla'} a iluminação deste PC. Para usar outro programa, feche {many ? 'esses' : 'esse'} antes: dois ao mesmo tempo fazem as cores piscarem.
          </Note>
        ))}
      <div className="grid items-start gap-5 xl:grid-cols-[minmax(0,1.35fr)_minmax(0,1fr)]">
        <Card
          title="Programas de iluminação"
          subtitle={!s.on ? 'Ligar só conecta. Nada muda até você escolher um efeito.' : s.components.length ? `${plural(s.components.length, 'componente', 'componentes')}, ${active} em controle` : 'Nenhum componente conectado ainda.'}
          action={s.on && <IconButton icon={RefreshCw} label="Procurar de novo" onClick={() => void run(() => api('rgb.refresh'))} />}
        >
          {s.sources.map((x) => (
            <Source key={x.id} x={x} s={s} run={run} />
          ))}
        </Card>
        <Card title="Ajustes">
          <SettingRow title="Manter ao reiniciar" hint="Aplica as mesmas cores quando o alkaline abrir.">
            <Toggle label="Manter ao reiniciar" checked={s.restoreOnStart} onChange={(on) => void run(() => api('rgb.config', { restoreOnStart: on }))} />
          </SettingRow>
          <SettingRow title="Efeitos do próprio componente" hint="Respiração e arco-íris sem gastar CPU, mas cada peça segue o seu ritmo.">
            <Toggle label="Efeitos do próprio componente" checked={s.hardware} onChange={(on) => void run(() => api('rgb.config', { hardware: on }))} />
          </SettingRow>
          <SettingRow title="Porta do OpenRGB" hint="Só mude se você mudou no OpenRGB.">
            <NumberInput label="Porta do OpenRGB" min={1024} max={65535} value={s.port} onCommit={(port) => void run(() => api('rgb.config', { port }))} />
          </SettingRow>
        </Card>
      </div>
      {s.on && s.components.length === 0 && (
        <Card>
          <Empty icon={Lightbulb} title="Nenhum componente conectado">
            {missing ? 'O alkaline acende as luzes pelo programa que fala com elas. O OpenRGB é gratuito e cobre a maioria das marcas.' : 'Abra um dos programas acima. O alkaline procura de novo a cada 5 segundos.'}
          </Empty>
        </Card>
      )}
      {s.components.length > 0 && (
        <>
          <div className="grid items-start gap-5 xl:grid-cols-2">
            <All s={s} run={run} />
            <Presets s={s} run={run} />
          </div>
          <div className="grid items-start gap-5 xl:grid-cols-2">
            {s.components.map((c) => (
              <Component key={c.key} c={c} s={s} run={run} />
            ))}
          </div>
        </>
      )}
      <Console s={s} />
    </>
  )
}

function Source({ x, s, run }: { x: RgbSourceInfo; s: RgbStatus; run: Run }) {
  const n = s.components.filter((c) => c.source === x.id).length
  const [text, badge] = ((): [string, { tone: 'ok' | 'warn' | 'neutral'; label: string }] => {
    if (x.state === 'connected') return [[x.version, plural(n, 'componente', 'componentes')].filter(Boolean).join(' · '), { tone: 'ok', label: 'Conectado' }]
    if (x.state === 'failed') return [x.error ?? 'A conexão falhou.', { tone: 'warn', label: 'Sem conexão' }]
    if (x.serving) return [s.on ? 'Conectando.' : 'Pronto para conectar.', { tone: 'neutral', label: 'Aberto' }]
    if (x.program === 'open') return [x.id === 'openrgb' ? 'Aberto sem o servidor. Nele, abra SDK Server e clique em Start Server.' : 'Aberto, mas sem responder ao alkaline.', { tone: 'warn', label: 'Sem servidor' }]
    if (x.program === 'installed') return ['Fechado agora.', { tone: 'neutral', label: 'Instalado' }]
    return [ABOUT[x.id], { tone: 'neutral', label: 'Não encontrado' }]
  })()
  const open = async () => {
    try {
      await api('rgb.open', { source: x.id })
      toast.info(`Abrindo o ${NAMES[x.id]}. A conexão leva alguns segundos.`)
    } catch (e) {
      fail(e)
    }
  }
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-2 border-b border-line-soft py-3 first:pt-0 last:border-0 last:pb-0">
      <div className="min-w-48 flex-1">
        <div className="flex items-center gap-2.5 font-medium">
          {NAMES[x.id]}
          <Badge tone={badge.tone}>{badge.label}</Badge>
        </div>
        <p className="mt-0.5 text-[13px] text-mute">{text}</p>
      </div>
      {!x.serving && x.program === 'installed' && (
        <Button size="sm" onClick={() => void open()}>
          {x.id === 'openrgb' ? 'Abrir com o servidor' : 'Abrir'}
        </Button>
      )}
      {x.program === 'missing' && !x.serving && (
        <div className="flex gap-2">
          {x.id === 'openrgb' && (
            <Button size="sm" icon={FolderOpen} onClick={() => void run(() => api('rgb.choose'))}>
              Já tenho
            </Button>
          )}
          <Button size="sm" onClick={() => void openExternal(SITES[x.id])}>
            Site oficial
          </Button>
        </div>
      )}
    </div>
  )
}

/** Um componente que grava cada mudança só aceita cores paradas ou os efeitos dele. */
const accepts = (c: RgbComponent) => (c.ability === 'per_led' || c.ability === 'single' ? undefined : (e: RgbEffect) => c.native.includes(e) || (c.ability === 'slow' && !isAnimated(e)))

function Unread({ look, s }: { look: RgbLook | null | undefined; s: RgbStatus }) {
  const missing = (look?.effect === 'cpu_temp' && !s.readings.cpuTemp) || (look?.effect === 'gpu_temp' && !s.readings.gpuTemp)
  if (!missing) return null
  return <p className="mt-3 text-[13px] text-warn">Este PC não informa essa temperatura agora. O componente fica com a cor escolhida até a leitura voltar.</p>
}

function All({ s, run }: { s: RgbStatus; run: Run }) {
  const [look, setLook] = useState<RgbLook>(() => s.components.find((c) => c.choice)?.choice?.look ?? FIRST)
  const [busy, setBusy] = useState(false)
  const apply = async () => {
    const skipped = s.components.filter((c) => accepts(c)?.(look.effect) === false).map((c) => c.name)
    setBusy(true)
    const ok = await run(() => api('rgb.set', { look }))
    setBusy(false)
    if (ok && skipped.length) toast.info(`Sem mudança em ${skipped.join(', ')}: não aceita este efeito.`)
  }
  return (
    <Card
      title="Todos os componentes"
      action={
        <Button size="sm" busy={busy} onClick={() => void apply()}>
          Aplicar a todos
        </Button>
      }
    >
      <LookEditor label="todos os componentes" look={look} onChange={(l) => l && setLook(l)} />
      <Unread look={look} s={s} />
    </Card>
  )
}

function Presets({ s, run }: { s: RgbStatus; run: Run }) {
  const [name, setName] = useState('')
  const [asking, setAsking] = useState(false)
  const save = async () => {
    if (!(await run(() => api('rgb.savePreset', { name }), 'Predefinição salva.'))) return
    setAsking(false)
    setName('')
  }
  return (
    <Card
      title="Predefinições"
      subtitle="Um perfil de jogo também pode escolher uma delas."
      action={
        <Button size="sm" disabled={!s.components.some((c) => c.choice)} onClick={() => setAsking(true)}>
          Salvar a atual
        </Button>
      }
    >
      {s.presets.length === 0 && <p className="text-[13px] text-mute">Escolha os efeitos e salve para voltar a eles com um clique.</p>}
      {s.presets.map((p) => (
        <div key={p.id} className="flex items-center gap-3 border-b border-line-soft py-2 first:pt-0 last:border-0 last:pb-0">
          <span className="min-w-0 flex-1 truncate">
            {p.name} <span className="text-[13px] text-mute">· {plural(p.components, 'componente', 'componentes')}</span>
          </span>
          {p.current ? (
            <Badge tone="ok">Em uso</Badge>
          ) : (
            <Button size="sm" onClick={() => void run(() => api('rgb.applyPreset', { id: p.id }))}>
              Aplicar
            </Button>
          )}
          <IconButton icon={Trash2} label={`Apagar ${p.name}`} onClick={() => void run(() => api('rgb.deletePreset', { id: p.id }))} />
        </div>
      ))}
      {asking && (
        <Modal
          title="Salvar predefinição"
          onClose={() => setAsking(false)}
          footer={
            <>
              <Button onClick={() => setAsking(false)}>Cancelar</Button>
              <Button variant="primary" disabled={!name.trim()} onClick={() => void save()}>
                Salvar
              </Button>
            </>
          }
        >
          <TextInput autoFocus aria-label="Nome" placeholder="Nome, como Noite ou Jogo" maxLength={40} className="w-full" value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && name.trim() && void save()} />
        </Modal>
      )}
    </Card>
  )
}

function Component({ c, s, run }: { c: RgbComponent; s: RgbStatus; run: Run }) {
  const [zones, setZones] = useState(false)
  const Icon = ICONS[c.kind] ?? Lightbulb
  const leds = c.zones.reduce((n, z) => n + z.leds, 0)
  const set = (look: RgbLook | null, zone?: number) => void run(() => api('rgb.set', { key: c.key, ...(zone !== undefined && { zone }), ...(look && { look }) }))
  const hasZones = c.ability === 'per_led' && (c.zones.length > 1 || c.zones.some((z) => z.min !== z.max))
  return (
    <Card>
      <div className="mb-4 flex items-center gap-3.5">
        <span className="relative grid size-10 shrink-0 place-items-center rounded-xl border border-line bg-track text-mute">
          <Icon size={19} strokeWidth={1.7} aria-hidden />
          {c.now && <span className="absolute -right-1 -bottom-1 size-3.5 rounded-full border-2 border-(--card-bottom)" style={{ background: c.now }} data-tip="Cor enviada agora" />}
        </span>
        <div className="min-w-0 flex-1">
          <h2 className="truncate text-[15px] leading-6 font-semibold">{c.name}</h2>
          <p className="truncate text-[13px] text-mute">{[NAMES[c.source], c.vendor !== c.name && c.vendor, plural(leds, 'LED', 'LEDs')].filter(Boolean).join(' · ')}</p>
        </div>
        {c.choice && (
          <Button size="sm" icon={Undo2} onClick={() => set(null)}>
            Devolver
          </Button>
        )}
      </div>
      {c.ability === 'none' && c.native.length === 0 ? (
        <p className="text-[13px] text-mute">Este componente não aceita cores do alkaline.</p>
      ) : (
        <LookEditor label={c.name} none="Original, sem mexer" look={c.choice?.look ?? null} allowed={accepts(c)} onChange={(l) => set(l)} />
      )}
      <Unread look={c.choice?.look} s={s} />
      {c.ability === 'slow' && <p className="mt-3 text-[13px] text-mute">Este componente grava cada cor na própria memória. Para não gastá-la, as animações do alkaline ficam de fora.</p>}
      {c.error && <p className="mt-3 text-[13px] text-warn">{c.error}</p>}
      {hasZones && (
        <div className="mt-4 border-t border-line-soft pt-3">
          <button type="button" aria-expanded={zones} onClick={() => setZones(!zones)} className="flex items-center gap-1.5 text-[13px] text-mute hover:text-ink">
            <ChevronDown size={15} className={cn('transition-transform', zones && 'rotate-180')} aria-hidden />
            {plural(c.zones.length, 'zona', 'zonas')}
          </button>
          {zones &&
            c.zones.map((z, i) => (
              <div key={i} className="mt-4">
                <div className="mb-2 flex items-center justify-between gap-3">
                  <span className="truncate font-medium">{z.name}</span>
                  {z.min !== z.max ? (
                    <NumberInput label={`LEDs em ${z.name}`} unit="LEDs" min={z.min} max={z.max} value={z.leds} onCommit={(n) => void run(() => api('rgb.resize', { key: c.key, zone: i, leds: n }))} />
                  ) : (
                    <span className="num text-[13px] text-mute">{plural(z.leds, 'LED', 'LEDs')}</span>
                  )}
                </div>
                {z.leds > 0 ? <LookEditor label={z.name} none="Igual ao componente" look={c.choice?.zones[i] ?? null} onChange={(l) => set(l, i)} /> : <p className="text-[13px] text-mute">Informe quantos LEDs estão ligados neste conector.</p>}
              </div>
            ))}
        </div>
      )}
    </Card>
  )
}

function Console({ s }: { s: RgbStatus }) {
  const [open, setOpen] = useState(false)
  const q = useApi('rgb.console', undefined, { every: 1000, enabled: open })
  const lines = q.data ?? []
  const copyAll = () => {
    const parts = s.components.map((c) => [`${NAMES[c.source]}: ${c.name}`, ...c.info.map(([k, v]) => `  ${k}: ${v}`)].join('\n'))
    const log = lines.map((l) => `${time(l.ts)}  ${NAMES[l.source]}  ${l.text}`)
    void copy([...parts, '', ...log].join('\n'), 'Copiado.')
  }
  return (
    <Card>
      <div className="flex items-center justify-between gap-4">
        <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="flex items-center gap-2 text-[15px] font-semibold">
          <ChevronDown size={17} className={cn('text-mute transition-transform', open && 'rotate-180')} aria-hidden />
          Console técnico
        </button>
        {open && (
          <div className="flex gap-2">
            <Button size="sm" icon={Copy} disabled={lines.length === 0} onClick={copyAll}>
              Copiar
            </Button>
            <Button size="sm" onClick={() => void api('rgb.clearConsole').then(q.refresh, fail)}>
              Limpar
            </Button>
          </div>
        )}
      </div>
      {open && (
        <>
          {s.components.length > 0 && (
            <div className="mt-4 grid gap-x-8 gap-y-3 text-[12.5px] lg:grid-cols-2">
              {s.components.map((c) => (
                <div key={c.key} className="min-w-0">
                  <div className="font-medium">{c.name}</div>
                  {c.info.map(([k, v]) => (
                    <div key={k} className="truncate text-mute" data-tip={v.length > 60 ? v : undefined}>
                      {k}: <span className="selectable text-ink">{v}</span>
                    </div>
                  ))}
                </div>
              ))}
            </div>
          )}
          <div className="selectable mt-4 max-h-72 overflow-auto rounded-lg border border-line bg-track p-3 font-mono text-[12px] leading-5">
            {lines.length === 0 && <span className="text-mute">Nenhuma conversa registrada desde que o alkaline abriu.</span>}
            {[...lines].reverse().map((l) => (
              <div key={l.seq}>
                <span className="text-mute">
                  {time(l.ts)} {NAMES[l.source]}
                </span>{' '}
                {l.text}
              </div>
            ))}
          </div>
          {s.on && <p className="num mt-2 text-[12.5px] text-mute">{plural(s.fps, 'quadro enviado', 'quadros enviados')} no último segundo.</p>}
        </>
      )}
    </Card>
  )
}
