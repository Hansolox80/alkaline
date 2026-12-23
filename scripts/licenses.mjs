// Gathers the licenses of everything that ships inside alkaline into a single text.
// usage: node scripts/licenses.mjs <output.txt> [--sensors]   (--sensors includes the libraries of the sensors component)
import { execFileSync } from 'node:child_process'
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const [out, ...flags] = process.argv.slice(2)
if (!out) throw new Error('Tell the output file.')
const read = (p) => readFileSync(p, 'utf8')
const json = (p) => JSON.parse(read(p))

/** License texts of a folder. Where there is a choice between MIT and another one, the MIT text is enough. */
function texts(dir) {
  const files = readdirSync(dir).filter((f) => /^(licen[cs]e|copying|notice|unlicense|copyright)/i.test(f) && !/\.(json|html|rs|js)$/i.test(f))
  const mit = files.filter((f) => /mit/i.test(f))
  return (mit.length ? mit : files).filter((f) => existsSync(join(dir, f))).flatMap((f) => {
    try {
      return [read(join(dir, f)).replace(/\r/g, '').trim()]
    } catch {
      return [] // a folder with the name of a license
    }
  })
}

function rust() {
  const args = ['metadata', '--format-version', '1', '--locked', '--filter-platform', 'x86_64-pc-windows-msvc']
  const m = JSON.parse(execFileSync('cargo', args, { cwd: join(root, 'src-tauri'), maxBuffer: 1 << 28, stdio: ['ignore', 'pipe', 'ignore'] }))
  const nodes = new Map(m.resolve.nodes.map((n) => [n.id, n]))
  // Only what is linked into the executable: build dependencies stay out.
  const used = new Set()
  const visit = (id) => {
    if (used.has(id)) return
    used.add(id)
    for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind === null)) visit(d.pkg)
  }
  visit(m.resolve.root)
  used.delete(m.resolve.root)
  return m.packages
    .filter((p) => used.has(p.id))
    .map((p) => ({ name: p.name, version: p.version, license: p.license ?? 'see text', url: p.repository ?? p.homepage ?? '', texts: texts(dirname(p.manifest_path)) }))
}

function npm() {
  const lock = json(join(root, 'package-lock.json')).packages
  return Object.entries(lock)
    .filter(([path, p]) => path && !p.dev && !p.optional && !path.includes('/@types/'))
    .map(([path, p]) => {
      const dir = join(root, path)
      const j = json(join(dir, 'package.json'))
      const url = typeof j.repository === 'string' ? j.repository : (j.repository?.url ?? j.homepage ?? '')
      return { name: j.name, version: p.version, license: j.license ?? 'see text', url: url.replace(/^git\+/, '').replace(/\.git$/, ''), texts: texts(dir) }
    })
}

function nuget() {
  const assets = json(join(root, 'sidecar/alkaline-sensors/obj/project.assets.json'))
  const folders = Object.keys(assets.packageFolders)
  return Object.entries(assets.libraries)
    .filter(([id, l]) => l.type === 'package' && !/ReferenceAssemblies/i.test(id))
    .map(([id, l]) => {
      const [name, version] = id.split('/')
      const dir = folders.map((f) => join(f, l.path)).find((d) => existsSync(d)) ?? join(homedir(), '.nuget/packages', l.path)
      const spec = read(join(dir, readdirSync(dir).find((f) => f.endsWith('.nuspec'))))
      const tag = (t) => new RegExp(`<${t}[^>]*>([^<]*)</${t}>`).exec(spec)?.[1]?.trim()
      const url = /<repository[^>]*url="([^"]+)"/.exec(spec)?.[1] ?? tag('projectUrl') ?? ''
      // Some packages point to a file instead of naming the license.
      const license = /<license type="file"/.test(spec) ? 'text below' : (tag('license') ?? tag('licenseUrl') ?? 'see project')
      return { name, version, license, url, texts: texts(dir) }
    })
}

const icue = { name: 'iCUE SDK', version: '4.0.84', license: 'MIT', url: 'https://github.com/CorsairOfficial/cue-sdk', texts: [read(join(root, 'src-tauri/resources/icue/LICENSE.txt')).trim()] }
const all = [...rust(), ...npm(), ...(flags.includes('--sensors') ? nuget() : []), icue].sort((a, b) => a.name.localeCompare(b.name))

const groups = new Map()
for (const p of all) for (const t of p.texts) {
  const key = t.replace(/\s+/g, ' ')
  groups.set(key, { text: t, names: [...(groups.get(key)?.names ?? []), `${p.name} ${p.version}`] })
}
const bar = '─'.repeat(78)
const list = all.map((p) => `${p.name} ${p.version}: ${p.license}${p.url ? `. ${p.url}` : ''}`)
const body = [...groups.values()].map((g) => `${bar}\n${g.names.join(', ')}\n${bar}\n\n${g.text}\n`)
const version = json(join(root, 'package.json')).version
writeFileSync(
  out,
  // With a BOM, any Notepad shows the accents in the names.
  `\uFEFFalkaline ${version}\n\n${read(join(root, 'LICENSE')).trim()}\n\n\nTHIRD-PARTY COMPONENTS\n\nalkaline uses the components below. Each one remains under its own license, and its source code is at the address given.\n\n${list.join('\n')}\n\n\nLICENSE TEXTS\n\n${body.join('\n')}`.replace(/\n/g, '\r\n'),
)
const bare = all.filter((p) => !p.texts.length).map((p) => p.name)
console.log(`${all.length} components, ${groups.size} texts${bare.length ? `; without a text of their own: ${bare.join(', ')}` : ''}`)
