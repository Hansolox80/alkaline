/** Picture of 1600×900 with the look of alkaline, for the cards that the person shares. */

const W = 1600
const H = 900
const EDGE = 72
export const TONES = { ink: '#f3f5f7', mute: '#98a0a9', ok: '#a5c0b2', warn: '#c9b48c', crit: '#cc8f94' }
const SURFACE = { page: '#1a1d20', top: '#24282d', bottom: '#21252a', line: 'rgba(255,255,255,0.09)' }
const font = (weight: number, px: number) => `${weight} ${px}px Inter, "Segoe UI", sans-serif`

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
  c.strokeStyle = TONES.ink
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

export interface PosterContent {
  brand: string
  /** Large number at the top right, and what it is. */
  score?: { value: string; label: string; color: string }
  /** Six blocks in two columns: small name, large text and details. */
  cells: [label: string, big: string, small: string][]
  foot: string
  footRight?: string
}

export async function drawPoster(canvas: HTMLCanvasElement, p: PosterContent): Promise<void> {
  await Promise.all([document.fonts.load(font(600, 34)), document.fonts.load(font(400, 24))])
  // Its screen closed in the meantime and gave the picture back.
  if (!canvas.width) return
  canvas.width = W
  canvas.height = H
  const c = canvas.getContext('2d')!
  c.fillStyle = SURFACE.page
  c.fillRect(0, 0, W, H)
  c.textBaseline = 'alphabetic'
  const text = (s: string, x: number, y: number, f: string, color: string, max = W, align: CanvasTextAlign = 'left') => {
    c.font = f
    c.fillStyle = color
    c.textAlign = align
    c.fillText(fit(c, s, max), x, y)
  }

  logo(c, EDGE, 60, 60)
  text(p.brand, 150, 104, font(600, 40), TONES.ink)
  if (p.score) {
    text(p.score.value, W - EDGE, 100, font(600, 52), p.score.color, 200, 'right')
    text(p.score.label, W - EDGE, 132, font(400, 22), TONES.mute, 500, 'right')
  }

  const gap = 24
  const cw = (W - EDGE * 2 - gap) / 2
  const ch = 188
  p.cells.forEach(([label, big, small], i) => {
    const x = EDGE + (i % 2) * (cw + gap)
    const y = 180 + Math.floor(i / 2) * (ch + gap)
    const g = c.createLinearGradient(0, y, 0, y + ch)
    g.addColorStop(0, SURFACE.top)
    g.addColorStop(1, SURFACE.bottom)
    c.beginPath()
    c.roundRect(x, y, cw, ch, 18)
    c.fillStyle = g
    c.fill()
    c.strokeStyle = SURFACE.line
    c.lineWidth = 1.5
    c.stroke()
    text(label, x + 32, y + 50, font(400, 22), TONES.mute, cw - 64)
    // A long name gets a smaller letter before it is cut.
    const letter = [34, 32, 30, 28].find((px) => ((c.font = font(600, px)), c.measureText(big).width <= cw - 64)) ?? 28
    text(big, x + 32, y + 102, font(600, letter), TONES.ink, cw - 64)
    text(small, x + 32, y + 146, font(400, 24), TONES.mute, cw - 64)
  })

  text(p.foot, EDGE, H - 48, font(400, 21), TONES.mute, 1000)
  if (p.footRight) text(p.footRight, W - EDGE, H - 48, font(400, 21), TONES.mute, 500, 'right')
}

/** The same picture in base64, as the save dialog expects it. */
export async function posterPng(p: PosterContent): Promise<string> {
  const c = document.createElement('canvas')
  await drawPoster(c, p)
  const png = c.toDataURL('image/png').split(',')[1]!
  c.width = c.height = 0
  return png
}
