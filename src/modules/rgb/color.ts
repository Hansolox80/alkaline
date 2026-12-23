/** Matiz, saturação e cor. O brilho fica fora: ele tem o próprio controle em cada efeito. */

export interface Tint {
  /** 0 a 360. */
  hue: number
  /** 0 a 100. */
  sat: number
}

const HEX = /^#?([0-9a-f]{6})$/i

/** "#RRGGBB" em maiúsculas, ou `null` se o texto não for uma cor. */
export function cleanHex(text: string): string | null {
  const m = HEX.exec(text.trim())
  return m?.[1] ? `#${m[1].toUpperCase()}` : null
}

const channels = (hex: string): [number, number, number] => {
  const v = parseInt(hex.slice(1), 16)
  return [(v >> 16) & 255, (v >> 8) & 255, v & 255]
}

export function toHex({ hue, sat }: Tint): string {
  const s = sat / 100
  const part = (n: number) => {
    const k = (n + hue / 60) % 6
    return Math.round(255 * (1 - s * Math.max(0, Math.min(k, 4 - k, 1))))
  }
  return `#${[part(5), part(3), part(1)].map((c) => c.toString(16).padStart(2, '0')).join('')}`.toUpperCase()
}

/** Um cinza não tem matiz: nesse caso vale o último escolhido. */
export function toTint(hex: string, keep = 0): Tint {
  const [r, g, b] = channels(cleanHex(hex) ?? '#FFFFFF')
  const max = Math.max(r, g, b)
  const d = max - Math.min(r, g, b)
  if (d === 0) return { hue: keep, sat: 0 }
  const h = max === r ? ((g - b) / d + 6) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4
  return { hue: Math.round(h * 60) % 360, sat: Math.round((d / max) * 100) }
}
