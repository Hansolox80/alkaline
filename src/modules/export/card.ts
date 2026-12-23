import { t } from '@/i18n'
import { hertz, mem, num } from '@/lib/format'
import { scoreLabel } from '@/modules/overview/audit'
import { busLabel } from '@/modules/system/System'
import type { Report } from '@/types/ipc'
import { madeAt, ok } from './data'

const W = 1600
const H = 900
const C = { bg: '#1a1d20', top: '#262b30', bottom: '#21252a', line: 'rgba(255,255,255,0.09)', ink: '#f3f5f7', mute: '#949ca5', ok: '#6ee7b7', warn: '#e5b567', crit: '#e06c75' }
const font = (w: number, px: number) => `${w} ${px}px Inter, "Segoe UI", sans-serif`

function fit(c: CanvasRenderingContext2D, text: string, max: number): string {
  if (c.measureText(text).width <= max) return text
  let t = text
  while (t.length > 1 && c.measureText(`${t}…`).width > max) t = t.slice(0, -1)
  return `${t.trimEnd()}…`
}

function logo(c: CanvasRenderingContext2D, x: number, y: number, size: number) {
  c.save()
  c.translate(x, y)
  c.scale(size / 24, size / 24)
  c.strokeStyle = C.ink
  c.lineWidth = 1.35
  c.lineJoin = 'round'
  c.lineCap = 'round'
  c.beginPath()
  c.roundRect(2.5, 2.5, 19, 19, 4.5)
  c.stroke()
  c.stroke(new Path2D('M12 6.9 17.1 12 12 17.1 6.9 12Z'))
  c.stroke(new Path2D('m4 4 5.4 5.4M20 4l-5.4 5.4M4 20l5.4-5.4M20 20l-5.4-5.4'))
  c.restore()
}

/** 1600×900 card with a summary of the PC, to share on forums and social media. */
export async function drawCard(canvas: HTMLCanvasElement, r: Report): Promise<void> {
  await Promise.all([document.fonts.load(font(600, 34)), document.fonts.load(font(400, 24))])
  canvas.width = W
  canvas.height = H
  const c = canvas.getContext('2d')!
  c.fillStyle = C.bg
  c.fillRect(0, 0, W, H)
  c.textBaseline = 'alphabetic'

  const text = (s: string, x: number, y: number, f: string, color: string, max = W, align: CanvasTextAlign = 'left') => {
    c.font = f
    c.fillStyle = color
    c.textAlign = align
    c.fillText(fit(c, s, max), x, y)
  }

  logo(c, 72, 60, 60)
  text(r.brand.display, 150, 104, font(600, 40), C.ink)

  const audit = ok(r.audit)
  if (audit) {
    const tone = audit.score >= 75 ? C.ok : audit.score >= 50 ? C.warn : C.crit
    text(`${audit.score}`, W - 72, 100, font(600, 52), tone, 200, 'right')
    text(t('export.health', { word: scoreLabel(audit.score) }), W - 72, 132, font(400, 22), C.mute, 400, 'right')
  }

  const s = ok(r.system)
  const gpus = ok(r.gpus) ?? []
  const gpu = gpus.find((g) => !g.integrated) ?? gpus[0]
  const disks = ok(r.disks)?.disks ?? []
  const main = disks.find((d) => d.disk.system) ?? disks[0]
  const screen = s?.monitors.find((m) => m.primary) ?? s?.monitors[0]
  const chip = s?.cpu.topology
  const none = t('common.notReported')
  const cells: [string, string, string][] = [
    [t('system.cpu'), s?.cpu.name ?? none, chip ? t('export.cpuLine', { cores: chip.cores, threads: chip.threads, l3: mem(chip.l3) }) : ''],
    [t('nav.hw.gpu.title'), gpu?.name ?? none, gpu ? [gpu.vramBytes ? `${mem(gpu.vramBytes)} ${gpu.vramType ?? ''}` : t('export.sharedMemory'), gpu.driverPublic && `driver ${gpu.driverPublic}`].filter(Boolean).join(' · ') : ''],
    [
      t('gpu.memory'),
      s ? `${mem(s.memory.installed || s.memory.total, 0)} ${s.memory.kind ?? ''}`.trim() : none,
      s ? [s.memory.configured && `${num(s.memory.configured)} MT/s`, s.memory.channels === 1 ? t('system.single') : s.memory.channels === 2 ? t('system.dual') : null].filter(Boolean).join(' · ') : '',
    ],
    [t('export.board'), s ? [s.smbios.boardMaker, s.smbios.boardProduct].filter(Boolean).join(' ') || none : none, s?.smbios.biosVersion ? `BIOS ${s.smbios.biosVersion}` : ''],
    [
      t('panel.storage'),
      main?.disk.model ?? none,
      main ? [busLabel(main.disk), main.smart.lifePct.state === 'available' && t('disks.lifeLabel', { p: num(main.smart.lifePct.value) }), disks.length > 1 && `+${disks.length - 1}`].filter(Boolean).join(' · ') : '',
    ],
    ['Monitor', screen ? t('export.screenLine', { w: screen.current.width, h: screen.current.height, hz: hertz(screen.current.hz) }) : none, screen?.name ?? ''],
  ]

  const gap = 24
  const cw = (W - 144 - gap) / 2
  const ch = 188
  cells.forEach(([label, big, small], i) => {
    const x = 72 + (i % 2) * (cw + gap)
    const y = 180 + Math.floor(i / 2) * (ch + gap)
    const g = c.createLinearGradient(0, y, 0, y + ch)
    g.addColorStop(0, C.top)
    g.addColorStop(1, C.bottom)
    c.beginPath()
    c.roundRect(x, y, cw, ch, 18)
    c.fillStyle = g
    c.fill()
    c.strokeStyle = C.line
    c.lineWidth = 1.5
    c.stroke()
    text(label, x + 32, y + 50, font(400, 22), C.mute, cw - 64)
    text(big, x + 32, y + 102, font(600, 34), C.ink, cw - 64)
    text(small, x + 32, y + 146, font(400, 24), C.mute, cw - 64)
  })

  text(`${s?.os.name ?? 'Windows'} · ${madeAt(r)}`, 72, H - 48, font(400, 21), C.mute, 1000)
  if (r.anonymized) text(t('export.masked'), W - 72, H - 48, font(400, 21), C.mute, 500, 'right')
}
