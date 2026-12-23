// Generates the icons from the drawing of the logo. Usage: node scripts/make-icons.mjs <chrome>
// Each size is rendered separately: in the small ones the stroke gets thicker and the diagonals go away, to stay legible.
import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const chrome = process.argv[2] ?? 'google-chrome'
const out = new URL('../src-tauri/icons/', import.meta.url).pathname.replace(/^\/([A-Z]:)/, '$1')
const dir = mkdtempSync(join(tmpdir(), 'alk-icon-'))

/** `tile`: rounded dark background; without it, only the stroke is drawn (tray). */
function svg(size, { tile, ink }) {
  const small = size <= 24
  const stroke = size <= 16 ? 2.1 : small ? 1.8 : size <= 48 ? 1.5 : 1.3
  const mark = small
    ? '<rect x="3.4" y="3.4" width="17.2" height="17.2" rx="4.2"/><path d="M12 7.6 16.4 12 12 16.4 7.6 12Z"/>'
    : '<rect x="2.5" y="2.5" width="19" height="19" rx="4.5"/><path d="M12 6.9 17.1 12 12 17.1 6.9 12Z"/><path d="m4 4 5.4 5.4M20 4l-5.4 5.4M4 20l5.4-5.4M20 20l-5.4-5.4"/>'
  const scale = tile ? (small ? 0.84 : 0.66) : 1
  const t = (24 - 24 * scale) / 2
  const bg = tile
    ? '<defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#343a41"/><stop offset="1" stop-color="#1f2327"/></linearGradient></defs><rect x=".4" y=".4" width="23.2" height="23.2" rx="5.2" fill="url(#g)" stroke="rgba(255,255,255,.16)" stroke-width=".35"/>'
    : ''
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 24 24">${bg}<g transform="translate(${t} ${t}) scale(${scale})" fill="none" stroke="${ink}" stroke-width="${stroke / Math.sqrt(scale)}" stroke-linejoin="round" stroke-linecap="round">${mark}</g></svg>`
}

function png(size, opts, name) {
  const html = join(dir, `${name}.html`)
  const file = join(dir, `${name}.png`)
  writeFileSync(html, `<style>*{margin:0;padding:0}svg{display:block}</style>${svg(size, opts)}`)
  execFileSync(chrome, ['--headless=new', '--no-sandbox', '--disable-gpu', '--hide-scrollbars', '--default-background-color=00000000', `--window-size=${size},${size}`, `--screenshot=${file}`, `file://${html}`], { stdio: 'ignore' })
  return readFileSync(file)
}

/** ICO with PNG entries, accepted by Windows since Vista. */
function ico(images) {
  const head = Buffer.alloc(6 + 16 * images.length)
  head.writeUInt16LE(1, 2)
  head.writeUInt16LE(images.length, 4)
  let offset = head.length
  images.forEach(({ size, data }, i) => {
    const e = 6 + 16 * i
    head.writeUInt8(size % 256, e)
    head.writeUInt8(size % 256, e + 1)
    head.writeUInt16LE(1, e + 4)
    head.writeUInt16LE(32, e + 6)
    head.writeUInt32LE(data.length, e + 8)
    head.writeUInt32LE(offset, e + 12)
    offset += data.length
  })
  return Buffer.concat([head, ...images.map((i) => i.data)])
}

const app = { tile: true, ink: '#f3f5f7' }
const sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256]
writeFileSync(join(out, 'icon.ico'), ico(sizes.map((size) => ({ size, data: png(size, app, `app${size}`) }))))
writeFileSync(join(out, 'icon.png'), png(512, app, 'app512'))
// The tray icon follows the theme of the taskbar.
writeFileSync(join(out, 'tray-light.png'), png(32, { tile: false, ink: '#ffffff' }, 'tray-light'))
writeFileSync(join(out, 'tray-dark.png'), png(32, { tile: false, ink: '#181b1f' }, 'tray-dark'))
console.log('icons written to', out)
