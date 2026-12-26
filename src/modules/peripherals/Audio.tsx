import { AudioLines, Mic, MicOff, Play, Settings2, Square, Volume2 } from 'lucide-react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { Badge, Button, Card, Empty, LineChart, Note, Page, Select, Slider, Stat, Stats, Toggle, cn, type BadgeTone, type ChartSeries } from '@/components/ui'
import { useI18n, type PlainKey } from '@/i18n'
import { openExternal } from '@/lib/app'
import { num } from '@/lib/format'
import { toast } from '@/lib/toast'
import { useVisible } from '@/lib/window'
import { DB_MIN, chime, gainOf, levels, noiseLevel, sweep, toDb, tone, type NoiseLevel, type Side, type Tone } from './sound'

declare global {
  /** Exists in Chromium since version 110, but not yet in the TypeScript definitions. */
  interface AudioContext {
    setSinkId(id: string): Promise<void>
  }
}

/** One audio context per screen, created on the first sound and closed on leaving. */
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

/** Device names only show up after the microphone permission. */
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
  const { t } = useI18n()
  const audio = useAudio()
  const [granted, setGranted] = useState(false)
  const devices = useDevices(granted)
  return (
    <Page
      title={t('audio.title')}
      subtitle={t('audio.subtitle')}
      action={
        <Button icon={Settings2} onClick={() => void openExternal('ms-settings:sound')}>
          {t('audio.windows')}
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
  const { t } = useI18n()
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
  // Leaving the screen stops the sound.
  useEffect(() => stop, [stop])

  const fail = () => toast.error(t('audio.playFailed'))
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
      title={t('audio.output')}
      action={devices.length > 1 && <Select label={t('audio.outputDevice')} value={device} onChange={(v) => void change(v)} options={[{ value: '', label: t('audio.default') }, ...devices.filter((d) => d.deviceId !== 'default' && d.deviceId !== 'communications').map((d) => ({ value: d.deviceId, label: d.label }))]} className="max-w-72" />}
    >
      <div className="grid gap-x-12 gap-y-7 lg:grid-cols-2">
        <div>
          <h3 className="mb-1 font-medium">{t('audio.sides')}</h3>
          <p className="mb-3 text-[13px] text-mute">{t('audio.sidesHint')}</p>
          <div className="flex flex-wrap gap-2">
            <Button icon={Volume2} onClick={() => void side('left')}>
              {t('audio.left')}
            </Button>
            <Button icon={Volume2} onClick={() => void side('both')}>
              {t('audio.both')}
            </Button>
            <Button icon={Volume2} onClick={() => void side('right')}>
              {t('audio.right')}
            </Button>
          </div>
        </div>
        <div>
          <h3 className="mb-1 font-medium">{t('audio.volume')}</h3>
          <p className="mb-3 text-[13px] text-mute">{t('audio.volumeHint')}</p>
          <div className="flex items-center gap-4">
            <Slider
              label={t('audio.volume')}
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
          <h3 className="mb-1 font-medium">{t('audio.frequencies')}</h3>
          <p className="mb-3 text-[13px] text-mute">
            {t('audio.sweepHint')}
          </p>
          <div className="flex flex-wrap items-center gap-4">
            <Slider
              label={t('audio.frequency')}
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
                {t('common.stop')}
              </Button>
            ) : (
              <Button icon={Play} onClick={() => void start('tone')}>
                {t('audio.playTone')}
              </Button>
            )}
            {playing === 'sweep' ? (
              <Button icon={Square} onClick={stop}>
                {t('common.stop')}
              </Button>
            ) : (
              <Button icon={AudioLines} onClick={() => void start('sweep')}>
                {t('audio.sweep')}
              </Button>
            )}
          </div>
        </div>
      </div>
    </Card>
  )
}

const NOISE: Record<NoiseLevel, { label: PlainKey; tone: BadgeTone; text: PlainKey }> = {
  great: { label: 'audio.great', tone: 'ok', text: 'audio.greatText' },
  good: { label: 'audio.good', tone: 'ok', text: 'audio.goodText' },
  fair: { label: 'audio.fair', tone: 'warn', text: 'audio.fairText' },
  loud: { label: 'audio.loud', tone: 'crit', text: 'audio.loudText' },
}

interface MicState {
  stream: MediaStream
  analyser: AnalyserNode
  source: MediaStreamAudioSourceNode
  ctx: AudioContext
}

const HISTORY = 200

function Input({ audio, devices, onGranted }: { audio: Audio; devices: MediaDeviceInfo[]; onGranted: () => void }) {
  const { t } = useI18n()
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
      // Without the browser filters, to measure the microphone as it is.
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
      title={t('audio.mic')}
      subtitle={t('audio.micHint')}
      action={
        <>
          {mic && list.length > 1 && <Select label={t('audio.mic')} value={device} onChange={(v) => void open(v)} options={[{ value: '', label: t('audio.default') }, ...list.map((d) => ({ value: d.deviceId, label: d.label }))]} className="max-w-72" />}
          {mic && (
            <Button icon={MicOff} onClick={close}>
              {t('eco.turnOff')}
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
          title={problem === null ? t('audio.micOff') : { denied: t('audio.denied'), missing: t('audio.missing'), busy: t('audio.busy') }[problem]}
          action={
            <div className="flex gap-2">
              {problem === 'denied' && <Button onClick={() => void openExternal('ms-settings:privacy-microphone')}>{t('audio.openPrivacy')}</Button>}
              <Button variant="primary" icon={Mic} busy={opening} onClick={() => void open(device)}>
                {t('audio.micOn')}
              </Button>
            </div>
          }
        >
          {problem === 'denied' ? t('audio.allowHint') : t('audio.micAbout')}
        </Empty>
      )}
    </Card>
  )
}

function MicView({ mic }: { mic: MicState }) {
  const { t } = useI18n()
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
      // The connection disappears along with the microphone; only undo it if it still exists.
      try {
        source.disconnect(ctx.destination)
      } catch {
        /* already disconnected */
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
    // Half a second of waiting so that the mouse click doesn't count.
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
        toast.error(t('audio.replayFailed'))
      }
    }
    r.start()
    setMonitor(false)
    setJob('record')
    rec.current.timer = setTimeout(() => r.state === 'recording' && r.stop(), 5000)
  }

  const series = useMemo<ChartSeries[]>(() => [{ id: 'db', label: t('audio.level'), values: hist.v, area: true }], [hist])
  const clip = now.peak > -0.5
  const s = mic.stream.getAudioTracks()[0]?.getSettings()
  const n = noise === null ? null : NOISE[noiseLevel(noise)]
  return (
    <div className="flex flex-col gap-5">
      <Stats className="grid-cols-2 lg:grid-cols-4">
        <Stat label={t('audio.levelNow')} value={`${num(now.db)} dBFS`} hint={clip ? t('audio.clipping') : t('audio.levelHint')} tone={clip ? 'crit' : 'neutral'} />
        <Stat label={t('audio.peak')} value={`${num(now.peak)} dBFS`} />
        <Stat label={t('audio.noise')} value={noise === null ? '—' : `${num(noise)} dBFS`} hint={noise === null ? t('audio.notMeasured') : undefined} />
        <Stat label={t('audio.format')} value={s?.sampleRate ? `${num(s.sampleRate / 1000, 1, 0)} kHz` : '—'} hint={s?.channelCount ? (s.channelCount === 1 ? t('audio.mono') : t('audio.stereo')) : undefined} />
      </Stats>
      <LineChart times={hist.t} series={series} label={t('audio.micLevel')} height={150} unit="dBFS" min={-90} max={0} windowMs={10_000} />
      {n && (
        <div className="flex items-center gap-3">
          <Badge tone={n.tone}>{t(n.label)}</Badge>
          <span className="text-[13px] text-mute">{t(n.text)}</span>
        </div>
      )}
      <div className="flex flex-wrap items-center gap-3">
        <Button busy={job === 'noise'} disabled={job !== null} onClick={measure}>
          {job === 'noise' ? t('audio.quiet') : t('audio.measureNoise')}
        </Button>
        <Button icon={job === 'record' ? undefined : Mic} busy={job === 'record'} disabled={job !== null} onClick={record}>
          {job === 'record' ? t('audio.recording') : job === 'play' ? t('audio.playing') : t('audio.record')}
        </Button>
        <label className={cn('ml-auto flex items-center gap-3 text-[13px]', job && 'opacity-50')}>
          {t('audio.live')}
          <Toggle label={t('audio.liveLabel')} checked={monitor} disabled={job !== null} onChange={setMonitor} />
        </label>
      </div>
      {monitor && <Note tone="warn">{t('audio.feedback')}</Note>}
      <p className="text-[13px] text-mute">{t('audio.dbfs')}</p>
    </div>
  )
}
