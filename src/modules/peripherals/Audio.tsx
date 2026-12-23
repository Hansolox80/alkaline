import { AudioLines, Mic, MicOff, Play, Settings2, Square, Volume2 } from 'lucide-react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Badge, Button, Card, Empty, LineChart, Note, Page, Select, Slider, Stat, Toggle, cn, type BadgeTone, type ChartSeries } from '@/components/ui'
import { openExternal } from '@/lib/app'
import { num } from '@/lib/format'
import { useVisible } from '@/lib/ipc'
import { toast } from '@/lib/toast'
import { DB_MIN, chime, gainOf, levels, noiseLevel, sweep, toDb, tone, type NoiseLevel, type Side, type Tone } from './sound'

declare global {
  /** Existe no Chromium desde a versão 110, mas ainda não nas definições do TypeScript. */
  interface AudioContext {
    setSinkId(id: string): Promise<void>
  }
}

/** Um contexto de áudio por tela, criado no primeiro som e fechado ao sair. */
function useAudio(): { open: () => Promise<AudioContext>; setSink: (id: string) => Promise<void> } {
  const ref = useRef<AudioContext | null>(null)
  useEffect(
    () => () => {
      void ref.current?.close()
      ref.current = null
    },
    [],
  )
  return useMemo(
    () => ({
      open: async () => {
        const c = (ref.current ??= new AudioContext({ latencyHint: 'interactive' }))
        if (c.state === 'suspended') await c.resume()
        return c
      },
      setSink: async (id: string) => {
        const c = (ref.current ??= new AudioContext({ latencyHint: 'interactive' }))
        await c.setSinkId(id)
      },
    }),
    [],
  )
}

/** Os nomes dos aparelhos só aparecem depois da permissão de microfone. */
function useDevices(granted: boolean): MediaDeviceInfo[] {
  const [list, setList] = useState<MediaDeviceInfo[]>([])
  useEffect(() => {
    const md = navigator.mediaDevices
    if (!md) return
    let alive = true
    const load = () => void md.enumerateDevices().then((d) => alive && setList(d.filter((x) => x.label)))
    load()
    md.addEventListener('devicechange', load)
    return () => {
      alive = false
      md.removeEventListener('devicechange', load)
    }
  }, [granted])
  return list
}

export default function AudioPage() {
  const audio = useAudio()
  const [granted, setGranted] = useState(false)
  const devices = useDevices(granted)
  return (
    <Page
      title="Áudio e microfone"
      subtitle="Confere os dois lados da caixa ou fone, a faixa de frequências e o ruído do microfone"
      action={
        <Button icon={Settings2} onClick={() => void openExternal('ms-settings:sound')}>
          Som no Windows
        </Button>
      }
    >
      <Output audio={audio} devices={devices.filter((d) => d.kind === 'audiooutput')} />
      <Input audio={audio} devices={devices.filter((d) => d.kind === 'audioinput')} onGranted={() => setGranted(true)} />
    </Page>
  )
}

type Audio = ReturnType<typeof useAudio>

const fromSlider = (v: number) => Math.round(20 * 1000 ** (v / 1000))
const toSlider = (hz: number) => Math.round((Math.log10(hz / 20) / 3) * 1000)
const hzText = (hz: number) => (hz >= 1000 ? `${num(hz / 1000, 2)} kHz` : `${num(hz)} Hz`)

function Output({ audio, devices }: { audio: Audio; devices: MediaDeviceInfo[] }) {
  const [volume, setVolume] = useState(35)
  const [hz, setHz] = useState(440)
  const [playing, setPlaying] = useState<'tone' | 'sweep' | null>(null)
  const [device, setDevice] = useState('')
  const current = useRef<Tone | null>(null)

  const stop = useCallback(() => {
    current.current?.stop()
    current.current = null
    setPlaying(null)
  }, [])
  // Sair da tela interrompe o som.
  useEffect(() => stop, [stop])

  const fail = () => toast.error('Não foi possível tocar. Confira se há uma saída de som ligada.')
  const side = async (s: Side) => {
    try {
      chime(await audio.open(), s, gainOf(volume))
    } catch {
      fail()
    }
  }
  const start = async (kind: 'tone' | 'sweep') => {
    stop()
    try {
      const c = await audio.open()
      current.current = kind === 'tone' ? tone(c, hz, gainOf(volume)) : sweep(c, gainOf(volume), () => setPlaying(null))
      setPlaying(kind)
    } catch {
      fail()
    }
  }
  const change = async (id: string) => {
    try {
      await audio.setSink(id)
      setDevice(id)
    } catch {
      fail()
    }
  }
  return (
    <Card
      title="Saída de som"
      action={devices.length > 1 && <Select label="Aparelho de saída" value={device} onChange={(v) => void change(v)} options={[{ value: '', label: 'Padrão do Windows' }, ...devices.filter((d) => d.deviceId !== 'default' && d.deviceId !== 'communications').map((d) => ({ value: d.deviceId, label: d.label }))]} className="max-w-72" />}
    >
      <div className="grid gap-x-12 gap-y-7 lg:grid-cols-2">
        <div>
          <h3 className="mb-1 font-medium">Esquerda e direita</h3>
          <p className="mb-3 text-[13px] text-mute">O som deve sair só do lado indicado.</p>
          <div className="flex flex-wrap gap-2">
            <Button icon={Volume2} onClick={() => void side('left')}>
              Esquerda
            </Button>
            <Button icon={Volume2} onClick={() => void side('both')}>
              Os dois
            </Button>
            <Button icon={Volume2} onClick={() => void side('right')}>
              Direita
            </Button>
          </div>
        </div>
        <div>
          <h3 className="mb-1 font-medium">Volume do teste</h3>
          <p className="mb-3 text-[13px] text-mute">Comece baixo, principalmente com fones.</p>
          <div className="flex items-center gap-4">
            <Slider
              label="Volume do teste"
              min={0}
              max={100}
              value={volume}
              onChange={(v) => {
                setVolume(v)
                current.current?.setGain(gainOf(v))
              }}
            />
            <span className="num w-12 text-right">{volume}%</span>
          </div>
        </div>
        <div className="lg:col-span-2">
          <h3 className="mb-1 font-medium">Frequências</h3>
          <p className="mb-3 text-[13px] text-mute">
            Na varredura, o som vai do grave de 20 Hz ao agudo de 20 kHz em 15 segundos. Zumbidos ou trepidação indicam peça solta. É normal não ouvir os extremos.
          </p>
          <div className="flex flex-wrap items-center gap-4">
            <Slider
              label="Frequência"
              min={0}
              max={1000}
              value={toSlider(hz)}
              onChange={(v) => {
                const f = fromSlider(v)
                setHz(f)
                if (playing === 'tone') current.current?.setFrequency(f)
              }}
              className="min-w-60 flex-1"
            />
            <span className="num w-24 text-right">{hzText(hz)}</span>
            {playing === 'tone' ? (
              <Button icon={Square} onClick={stop}>
                Parar
              </Button>
            ) : (
              <Button icon={Play} onClick={() => void start('tone')}>
                Tocar tom
              </Button>
            )}
            {playing === 'sweep' ? (
              <Button icon={Square} onClick={stop}>
                Parar
              </Button>
            ) : (
              <Button icon={AudioLines} onClick={() => void start('sweep')}>
                Varredura
              </Button>
            )}
          </div>
        </div>
      </div>
    </Card>
  )
}

const NOISE: Record<NoiseLevel, { label: string; tone: BadgeTone; text: string }> = {
  great: { label: 'Muito baixo', tone: 'ok', text: 'Pronto para gravação.' },
  good: { label: 'Baixo', tone: 'ok', text: 'Bom para chamadas e transmissões.' },
  fair: { label: 'Perceptível', tone: 'warn', text: 'Quem ouve nota um chiado. Aproxime o microfone e reduza o ganho no Windows.' },
  loud: { label: 'Alto', tone: 'crit', text: 'O ruído atrapalha a voz. Verifique ventilador, cabo e o reforço (boost) do microfone.' },
}

interface MicState {
  stream: MediaStream
  analyser: AnalyserNode
  source: MediaStreamAudioSourceNode
  ctx: AudioContext
}

const HISTORY = 200

function Input({ audio, devices, onGranted }: { audio: Audio; devices: MediaDeviceInfo[]; onGranted: () => void }) {
  const [mic, setMic] = useState<MicState | null>(null)
  const [problem, setProblem] = useState<'denied' | 'missing' | 'busy' | null>(null)
  const [device, setDevice] = useState('')
  const [opening, setOpening] = useState(false)
  const live = useRef<MicState | null>(null)

  const close = useCallback(() => {
    live.current?.source.disconnect()
    live.current?.stream.getTracks().forEach((t) => t.stop())
    live.current = null
    setMic(null)
  }, [])
  useEffect(() => close, [close])

  const open = async (id: string) => {
    close()
    setOpening(true)
    setProblem(null)
    try {
      // Sem os filtros do navegador, para medir o microfone como ele é.
      const stream = await navigator.mediaDevices.getUserMedia({ audio: { ...(id ? { deviceId: { exact: id } } : {}), echoCancellation: false, noiseSuppression: false, autoGainControl: false } })
      const ctx = await audio.open()
      const source = ctx.createMediaStreamSource(stream)
      const analyser = ctx.createAnalyser()
      analyser.fftSize = 4096
      source.connect(analyser)
      stream.getAudioTracks()[0]?.addEventListener('ended', close)
      live.current = { stream, analyser, source, ctx }
      setMic(live.current)
      setDevice(id)
      onGranted()
    } catch (e) {
      const name = e instanceof DOMException ? e.name : ''
      setProblem(name === 'NotAllowedError' ? 'denied' : name === 'NotFoundError' || name === 'OverconstrainedError' ? 'missing' : 'busy')
    } finally {
      setOpening(false)
    }
  }
  const list = devices.filter((d) => d.deviceId !== 'default' && d.deviceId !== 'communications')
  return (
    <Card
      title="Microfone"
      subtitle="O som é processado só neste PC e nunca é gravado em disco"
      action={
        <>
          {mic && list.length > 1 && <Select label="Microfone" value={device} onChange={(v) => void open(v)} options={[{ value: '', label: 'Padrão do Windows' }, ...list.map((d) => ({ value: d.deviceId, label: d.label }))]} className="max-w-72" />}
          {mic && (
            <Button icon={MicOff} onClick={close}>
              Desligar
            </Button>
          )}
        </>
      }
    >
      {mic ? (
        <MicView key={mic.stream.id} mic={mic} />
      ) : (
        <Empty
          icon={Mic}
          title={problem === null ? 'O microfone está desligado' : { denied: 'O acesso ao microfone foi bloqueado', missing: 'Nenhum microfone encontrado', busy: 'Outro programa está usando o microfone com exclusividade' }[problem]}
          action={
            <div className="flex gap-2">
              {problem === 'denied' && <Button onClick={() => void openExternal('ms-settings:privacy-microphone')}>Abrir privacidade do Windows</Button>}
              <Button variant="primary" icon={Mic} busy={opening} onClick={() => void open(device)}>
                Ligar microfone
              </Button>
            </div>
          }
        >
          {problem === 'denied' ? 'Permita o microfone para aplicativos da área de trabalho e tente de novo.' : 'Mede o nível da voz, o ruído de fundo e permite ouvir a própria gravação.'}
        </Empty>
      )}
    </Card>
  )
}

function MicView({ mic }: { mic: MicState }) {
  const visible = useVisible()
  const [now, setNow] = useState({ db: DB_MIN, peak: DB_MIN })
  const [hist, setHist] = useState<{ t: number[]; v: number[] }>({ t: [], v: [] })
  const [noise, setNoise] = useState<number | null>(null)
  const [job, setJob] = useState<'noise' | 'record' | 'play' | null>(null)
  const [monitor, setMonitor] = useState(false)
  const quiet = useRef<{ from: number; sum: number; n: number } | null>(null)
  const rec = useRef<{ recorder?: MediaRecorder; player?: AudioBufferSourceNode; timer?: ReturnType<typeof setTimeout> }>({})

  useEffect(() => {
    if (!visible) return
    const buf = new Float32Array(mic.analyser.fftSize)
    const t = setInterval(() => {
      mic.analyser.getFloatTimeDomainData(buf)
      const l = levels(buf)
      const db = toDb(l.rms)
      setNow({ db, peak: toDb(l.peak) })
      setHist((h) => ({ t: [...h.t, Date.now()].slice(-HISTORY), v: [...h.v, db].slice(-HISTORY) }))
      const q = quiet.current
      if (!q || Date.now() < q.from) return
      q.sum += l.rms * l.rms
      q.n++
      if (Date.now() >= q.from + 3000) {
        setNoise(toDb(Math.sqrt(q.sum / q.n)))
        quiet.current = null
        setJob(null)
      }
    }, 50)
    return () => clearInterval(t)
  }, [mic, visible])

  useEffect(() => {
    if (!monitor) return
    const { source, ctx } = mic
    source.connect(ctx.destination)
    return () => {
      // A conexão some junto com o microfone; só desfaz se ela ainda existir.
      try {
        source.disconnect(ctx.destination)
      } catch {
        /* já desconectado */
      }
    }
  }, [monitor, mic])

  useEffect(() => {
    const r = rec.current
    return () => {
      clearTimeout(r.timer)
      if (r.recorder?.state === 'recording') r.recorder.stop()
      r.player?.stop()
    }
  }, [])

  const measure = () => {
    // Meio segundo de espera para o clique do mouse não entrar na conta.
    quiet.current = { from: Date.now() + 500, sum: 0, n: 0 }
    setJob('noise')
    setNoise(null)
  }
  const record = () => {
    const r = new MediaRecorder(mic.stream)
    const parts: Blob[] = []
    rec.current.recorder = r
    r.ondataavailable = (e) => parts.push(e.data)
    r.onstop = async () => {
      if (!mic.stream.active) return
      try {
        const buffer = await mic.ctx.decodeAudioData(await new Blob(parts, { type: r.mimeType }).arrayBuffer())
        const player = mic.ctx.createBufferSource()
        player.buffer = buffer
        player.connect(mic.ctx.destination)
        player.onended = () => setJob(null)
        rec.current.player = player
        player.start()
        setJob('play')
      } catch {
        setJob(null)
        toast.error('Não foi possível reproduzir a gravação.')
      }
    }
    r.start()
    setMonitor(false)
    setJob('record')
    rec.current.timer = setTimeout(() => r.state === 'recording' && r.stop(), 5000)
  }

  const series = useMemo<ChartSeries[]>(() => [{ id: 'db', label: 'Nível', values: hist.v, area: true }], [hist])
  const clip = now.peak > -0.5
  const s = mic.stream.getAudioTracks()[0]?.getSettings()
  const n = noise === null ? null : NOISE[noiseLevel(noise)]
  return (
    <div className="flex flex-col gap-5">
      <div className="grid grid-cols-2 gap-6 lg:grid-cols-4">
        <Stat label="Nível agora" value={`${num(now.db)} dBFS`} hint={clip ? 'saturando: reduza o ganho' : 'fale normalmente: ideal entre −30 e −12'} tone={clip ? 'crit' : 'neutral'} />
        <Stat label="Pico" value={`${num(now.peak)} dBFS`} />
        <Stat label="Ruído de fundo" value={noise === null ? '—' : `${num(noise)} dBFS`} hint={noise === null ? 'ainda não medido' : undefined} />
        <Stat label="Formato" value={s?.sampleRate ? `${num(s.sampleRate / 1000, 1, 0)} kHz` : '—'} hint={s?.channelCount ? (s.channelCount === 1 ? 'mono' : 'estéreo') : undefined} />
      </div>
      <LineChart times={hist.t} series={series} label="Nível do microfone" height={150} unit="dBFS" min={-90} max={0} windowMs={10_000} />
      {n && (
        <div className="flex items-center gap-3">
          <Badge tone={n.tone}>{n.label}</Badge>
          <span className="text-[13px] text-mute">{n.text}</span>
        </div>
      )}
      <div className="flex flex-wrap items-center gap-3">
        <Button busy={job === 'noise'} disabled={job !== null} onClick={measure}>
          {job === 'noise' ? 'Fique em silêncio' : 'Medir ruído de fundo'}
        </Button>
        <Button icon={job === 'record' ? undefined : Mic} busy={job === 'record'} disabled={job !== null} onClick={record}>
          {job === 'record' ? 'Gravando 5 segundos' : job === 'play' ? 'Reproduzindo' : 'Gravar 5 s e ouvir'}
        </Button>
        <label className={cn('ml-auto flex items-center gap-3 text-[13px]', job && 'opacity-50')}>
          Ouvir ao vivo
          <Toggle label="Ouvir o microfone ao vivo" checked={monitor} disabled={job !== null} onChange={setMonitor} />
        </label>
      </div>
      {monitor && <Note tone="warn">Use fones: com caixas de som, o microfone capta a si mesmo e apita.</Note>}
      <p className="text-[13px] text-mute">dBFS é a distância até o máximo que o microfone registra. Não é o volume do ambiente em decibéis, que exige um medidor calibrado.</p>
    </div>
  )
}
