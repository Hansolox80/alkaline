// Junta as licenças de tudo que vai dentro do alkaline em um único texto.
// uso: node scripts/licenses.mjs <saida.txt> [--sensors]   (--sensors inclui as bibliotecas do componente de sensores)
import { execFileSync } from 'node:child_process'
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const [out, ...flags] = process.argv.slice(2)
if (!out) throw new Error('Informe o arquivo de saída.')
const read = (p) => readFileSync(p, 'utf8')
const json = (p) => JSON.parse(read(p))

/** Textos de licença de uma pasta. Quando há escolha entre MIT e outra, basta o da MIT. */
function texts(dir) {
  const files = readdirSync(dir).filter((f) => /^(licen[cs]e|copying|notice|unlicense|copyright)/i.test(f) && !/\.(json|html|rs|js)$/i.test(f))
  const mit = files.filter((f) => /mit/i.test(f))
  return (mit.length ? mit : files).filter((f) => existsSync(join(dir, f))).flatMap((f) => {
    try {
      return [read(join(dir, f)).replace(/\r/g, '').trim()]
    } catch {
      return [] // pasta com nome de licença
    }
  })
}

function rust() {
  const args = ['metadata', '--format-version', '1', '--locked', '--filter-platform', 'x86_64-pc-windows-msvc']
  const m = JSON.parse(execFileSync('cargo', args, { cwd: join(root, 'src-tauri'), maxBuffer: 1 << 28, stdio: ['ignore', 'pipe', 'ignore'] }))
  const nodes = new Map(m.resolve.nodes.map((n) => [n.id, n]))
  // Só o que é ligado ao executável: dependências de compilação ficam de fora.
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
    .map((p) => ({ name: p.name, version: p.version, license: p.license ?? 'ver texto', url: p.repository ?? p.homepage ?? '', texts: texts(dirname(p.manifest_path)) }))
}

function npm() {
  const lock = json(join(root, 'package-lock.json')).packages
  return Object.entries(lock)
    .filter(([path, p]) => path && !p.dev && !p.optional && !path.includes('/@types/'))
    .map(([path, p]) => {
      const dir = join(root, path)
      const j = json(join(dir, 'package.json'))
      const url = typeof j.repository === 'string' ? j.repository : (j.repository?.url ?? j.homepage ?? '')
      return { name: j.name, version: p.version, license: j.license ?? 'ver texto', url: url.replace(/^git\+/, '').replace(/\.git$/, ''), texts: texts(dir) }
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
      // Alguns pacotes apontam para um arquivo no lugar do nome da licença.
      const license = /<license type="file"/.test(spec) ? 'texto abaixo' : (tag('license') ?? tag('licenseUrl') ?? 'ver projeto')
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
  // Com BOM, qualquer Bloco de Notas mostra os acentos.
  `\uFEFFalkaline ${version}\n\n${read(join(root, 'LICENSE')).trim()}\n\n\nCOMPONENTES DE TERCEIROS\n\nO alkaline usa os componentes abaixo. Cada um continua sob a própria licença, e o código-fonte está no endereço indicado.\n\n${list.join('\n')}\n\n\nTEXTOS DAS LICENÇAS\n\n${body.join('\n')}`.replace(/\n/g, '\r\n'),
)
const bare = all.filter((p) => !p.texts.length).map((p) => p.name)
console.log(`${all.length} componentes, ${groups.size} textos${bare.length ? `; sem texto próprio: ${bare.join(', ')}` : ''}`)
