import { Copy, ExternalLink, FileSearch, FolderOpen, MessageSquare, MoveRight, Play, ShieldCheck, Trash2 } from 'lucide-react'
import { useState } from 'react'
import { ask, Badge, Button, Card, Empty, IconButton, KV, Loading, Meter, Note, TextInput, type Row } from '@/components/ui'
import { useI18n, type I18n } from '@/i18n'
import { openExternal } from '@/lib/app'
import { copy } from '@/lib/copy'
import { fail } from '@/lib/fail'
import { dateTime, duration, facts, list, num, rate, size } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { useJob, type Job } from '@/lib/job'
import { go } from '@/lib/nav'
import { toast } from '@/lib/toast'
import type { AiFile, AiFileTask, AiInspection, AiIntegrity, AiSource } from '@/types/ai'
import type { Commands } from '@/types/ipc'
import { attention } from './describe'
import { kilo, million } from './format'
import { useRuntime } from './runtimes'
import { AiTerm, canChat, fileName, hashed, saveAi, sourceName, useAiSettings } from './shared'
import { talkTo } from './talk'
import { useLiveRuntimes } from './targets'

type Published = Commands['ai.official']['res']

/** Programs that only show what is in a folder of their own. */
const OWN_FOLDER: AiSource[] = ['lmstudio', 'jan', 'gpt4all', 'comfyui', 'webui', 'textgen', 'invokeai', 'swarmui', 'fooocus', 'sdnext', 'stabilitymatrix']

/** Everything the header of a model says, and what can be done with the file. */
export function Inspector({ path, file, onPath, refresh }: { path: string | null; file: AiFile | undefined; onPath: (p: string | null) => void; refresh: () => Promise<void> }) {
  const { t } = useI18n()
  const job = useJob('ai.file', 'ai.fileStart', 'ai.fileStop', 300)
  if (!path)
    return (
      <Card title={t('ai.look.title')} subtitle={<AiTerm k="gguf">{t('ai.look.about')}</AiTerm>}>
        <Empty icon={FileSearch} title={t('ai.look.choose')}>
          {t('ai.look.chooseHint')}
        </Empty>
      </Card>
    )
  const name = file?.name ?? fileName(path)
  return (
    <Card title={name} subtitle={file ? facts([sourceName(t, file.source), size(file.bytes), dateTime(file.modified)]) : path} action={<IconButton icon={FolderOpen} label={t('ai.common.reveal')} onClick={() => void api('app.reveal', { target: path }).catch(fail)} />}>
      <Details key={path} path={path} file={file} />
      <Actions key={`a-${path}`} path={path} name={name} file={file} job={job} onPath={onPath} refresh={refresh} />
      <Task path={path} file={file} job={job} />
    </Card>
  )
}

function Details({ path, file }: { path: string; file: AiFile | undefined }) {
  const { t } = useI18n()
  const known = !file || file.format === 'gguf'
  const q = useApi('ai.inspect', { path }, { enabled: known })
  if (!known)
    return (
      <>
        <KV rows={[[t('ai.quants.format'), file.format], [t('ai.look.files'), num(file.files.length)], file.repo ? ['Hugging Face', <Repo key="r" name={file.repo} />] : null]} />
        <p className="mt-3 text-[13px] text-mute">{t('ai.look.onlyGguf')}</p>
      </>
    )
  if (q.error) return <Note tone="crit">{q.error.message}</Note>
  if (!q.data) return <Loading />
  return <Header d={q.data} file={file} />
}

const Repo = ({ name }: { name: string }) => (
  <button type="button" className="inline-flex items-center gap-1.5 hover:underline" onClick={() => void openExternal(`https://huggingface.co/${name}`)}>
    {name}
    <ExternalLink size={12} aria-hidden />
  </button>
)

/** "32, with 8 of keys and values (GQA 4:1)" */
function heads(t: I18n['t'], i: AiInspection['info']): string {
  const n = num(i.model.heads)
  const a = attention(i.model.heads, i.kvHeads)
  if (!a) return n
  return a.ratio ? t('ai.look.gqa', { n, kv: a.kv, ratio: num(a.ratio, 1, 0) }) : t('ai.look.heads', { n, kv: a.kv })
}

function Header({ d, file }: { d: AiInspection; file: AiFile | undefined }) {
  const { t } = useI18n()
  const [all, setAll] = useState(false)
  const i = d.info
  const m = i.model
  const rows: (Row | false | null | undefined | '')[] = [
    [t('ai.look.arch'), i.arch],
    [t('ai.look.role'), t(`ai.role.${i.role}`)],
    [t('ai.models.params'), m.params ? million(m.params) : null],
    [t('ai.look.layers'), num(m.layers)],
    [<AiTerm key="q" k="quant" />, i.quant ? t('ai.look.bits', { name: i.quant, n: num(i.bits, 2) }) : null],
    [<AiTerm key="c" k="context">{t('ai.look.context')}</AiTerm>, m.context ? t('ai.look.tokens', { n: kilo(m.context) }) : null],
    m.heads > 0 && [t('ai.look.attention'), heads(t, i)],
    [t('ai.look.embd'), num(m.embd)],
    [t('ai.look.vocab'), num(m.vocab)],
    m.experts > 0 && [<AiTerm key="m" k="moe">{t('ai.look.experts')}</AiTerm>, t('ai.look.expertsOf', { n: m.experts, used: m.expertsUsed })],
    [<AiTerm key="t" k="template" />, i.chatTemplate ? t('ai.common.yes') : t('ai.common.no')],
    [t('ai.look.author'), i.author],
    [t('ai.look.license'), i.license],
  ]
  const more: (Row | false | null | undefined)[] = [
    [t('ai.look.name'), i.name],
    [t('ai.look.version'), `GGUF v${i.version}`],
    [t('ai.look.tokenizer'), i.tokenizer],
    i.feedForward !== null && [t('ai.look.ffn'), num(i.feedForward)],
    m.window > 0 && [t('ai.look.window'), t('ai.look.tokens', { n: kilo(m.window) })],
    [t('ai.look.files'), num(i.parts)],
    file?.repo ? ['Hugging Face', <Repo key="r" name={file.repo} />] : null,
    file && file.tags.length > 0 && ['Ollama', list(file.tags)],
    file && file.links.length > 0 && [t('ai.look.links'), num(file.links.length + 1)],
  ]
  const total = i.kinds.reduce((s, k) => s + k[2], 0)
  return (
    <>
      <KV rows={rows.map((r) => r || null)} />
      {all && (
        <>
          <KV rows={more} className="border-t border-line-soft" />
          <div className="mt-3 text-[13px] text-mute">{t('ai.look.tensors')}</div>
          <ul className="mt-2 flex flex-col gap-1.5">
            {i.kinds.map(([kind, n, bytes]) => (
              <li key={kind} className="grid grid-cols-[72px_minmax(0,1fr)_132px] items-center gap-3 text-[13px]">
                <span className="num">{kind}</span>
                <Meter value={bytes} max={total} label={kind} className="h-1.5" />
                <span className="num text-right text-mute">{`${num(n)} · ${size(bytes)}`}</span>
              </li>
            ))}
          </ul>
        </>
      )}
      <Button size="sm" variant="ghost" className="flush-left mt-2 self-start" aria-expanded={all} onClick={() => setAll(!all)}>
        {all ? t('ai.look.less') : t('ai.look.more')}
      </Button>
    </>
  )
}

function Actions({ path, name, file, job, onPath, refresh }: { path: string; name: string; file: AiFile | undefined; job: Job<AiFileTask>; onPath: (p: string | null) => void; refresh: () => Promise<void> }) {
  const { t } = useI18n()
  const settings = useAiSettings()
  const [busy, setBusy] = useState(false)
  useLiveRuntimes()
  const engine = useRuntime()
  // Ollama opens its own models by their name.
  const model = engine?.id === 'ollama' && !engine.remote && file?.source === 'ollama' ? file.tags[0] : undefined
  const use = async () => {
    if (!settings) return
    await saveAi({ server: { ...settings.server, model: path, gpuLayers: null, cpuMoe: null } })
    go('ai.engines', 'own-server')
  }
  const move = async () => {
    try {
      const to = await api('app.pickFolder')
      if (!to) return
      const body = [t('ai.move.body', { name, to }), file && OWN_FOLDER.includes(file.source) && t('ai.move.leaves', { program: sourceName(t, file.source) })].filter(Boolean).join(' ')
      if (await ask({ title: t('ai.move.title'), body, confirm: t('ai.move.ok') })) await job.start({ action: 'move', path, to })
    } catch (e) {
      fail(e)
    }
  }
  const remove = async (names: string[]) => {
    if (!file) return
    setBusy(true)
    if ((await removeModels(t, name, [path], { ...file, tags: names })).includes(path)) onPath(null)
    await refresh()
    setBusy(false)
  }
  return (
    <>
      {file && file.tags.length > 1 && !file.part && (
        <div className="mt-4 border-t border-line-soft pt-4 text-[13px]">
          <div className="text-mute">{t('ai.look.names')}</div>
          <ul className="mt-1">
            {file.tags.map((n) => (
              <li key={n} className="flush-end flex items-center gap-3">
                <span className="min-w-0 flex-1 truncate" data-tip={n}>
                  {n}
                </span>
                <IconButton icon={Trash2} label={t('ai.look.deleteName', { name: n })} disabled={job.running || busy} onClick={() => void remove([n])} />
              </li>
            ))}
          </ul>
          <p className="mt-1 text-[12.5px] text-mute">{t('ai.look.namesAbout')}</p>
        </div>
      )}
      <div className="mt-4 flex flex-wrap items-center gap-2 border-t border-line-soft pt-4">
        {(!file || canChat(file)) &&
          (model ? (
            <Button size="sm" icon={MessageSquare} onClick={() => talkTo({ runtime: 'ollama', model })}>
              {t('ai.look.talk')}
            </Button>
          ) : (
            <Button size="sm" icon={Play} onClick={() => void use()}>
              {t('ai.look.use')}
            </Button>
          ))}
        <Button size="sm" icon={ShieldCheck} disabled={job.running} onClick={() => void job.start({ action: 'check', path })} tip={t('ai.look.checkTip')}>
          {t('ai.look.check')}
        </Button>
        {file && (
          <>
            <Button size="sm" icon={MoveRight} disabled={job.running} onClick={() => void move()} tip={t('ai.look.moveTip')}>
              {t('ai.look.move')}
            </Button>
            <IconButton icon={Trash2} label={file.part ? t('ai.look.part', { n: file.tags.length, names: list(file.tags) }) : t('ai.look.delete')} disabled={job.running || busy || file.part} onClick={() => void remove(file.tags)} />
          </>
        )}
      </div>
    </>
  )
}

/** Asks and deletes, by the names of Ollama or by the files. Returns the files that left. */
export async function removeModels(t: I18n['t'], name: string, paths: string[], { tags, links }: Pick<AiFile, 'tags' | 'links'> = { tags: [], links: [] }): Promise<string[]> {
  const body = tags.length ? t('ai.del.ollama', { name: list(tags) }) : [t('ai.del.body', { name }), links.length > 0 && t('ai.del.links', { paths: list(links) })].filter(Boolean).join(' ')
  if (!(await ask({ title: t('ai.del.title'), body, confirm: t('ai.del.ok'), danger: true }))) return []
  try {
    let r = await api('ai.deleteFiles', { paths, forever: false, names: tags })
    const gone = r.paths
    if (r.tooBig.length && (await ask({ title: t('ai.del.bigTitle'), body: t('ai.del.bigBody', { names: list(r.tooBig.map(fileName)) }), confirm: t('ai.del.bigOk'), danger: true }))) {
      const failed = r.failed
      r = await api('ai.deleteFiles', { paths: r.tooBig, forever: true })
      r.failed.push(...failed)
      gone.push(...r.paths)
    }
    const n = tags.length ? r.names.length : gone.length
    if (r.failed.length) toast.error(r.failed.map((f) => `${hashed(f.path) ? name : fileName(f.path)}: ${f.error}`).join(' '))
    else if (n) toast.ok(t('ai.del.done', { n }))
    return gone
  } catch (e) {
    fail(e)
    return []
  }
}

/** Progress and result of the check or of the move. */
function Task({ path, file, job }: { path: string; file: AiFile | undefined; job: Job<AiFileTask> }) {
  const { t } = useI18n()
  const d = job.data
  if (!d?.action) return null
  if (job.running) {
    const speed = d.seconds > 0.5 ? d.done / d.seconds : null
    return (
      <div className="mt-4 rounded-lg bg-track px-4 py-3">
        <div className="mb-2 flex items-center justify-between gap-3 text-[13px]">
          <span className="min-w-0 truncate">{`${t(d.action === 'check' ? 'ai.job.checking' : `ai.job.${d.phase}`)} · ${d.name}`}</span>
          <Button size="sm" variant="ghost" className="flush-right" onClick={() => void job.stop()}>
            {t('common.cancel')}
          </Button>
        </div>
        <Meter value={d.done} max={d.total} label={t('common.progress')} />
        <div className="num mt-1.5 text-[12.5px] text-mute">
          {facts([t('comp.progress', { done: size(d.done), total: size(d.total) }), speed && rate(speed), speed && d.total > d.done && t('common.timeLeft', { t: duration(((d.total - d.done) / speed) * 1000) })])}
        </div>
      </div>
    )
  }
  const mine = d.path === path || d.to === path || d.checked.some((c) => c.path === path)
  if (!d.over || !mine) return null
  if (d.error)
    return (
      <div className="mt-4">
        <Note tone="crit">{d.error}</Note>
      </div>
    )
  if (d.to)
    return (
      <div className="mt-4">
        <Note>{t('ai.move.done', { to: d.to })}</Note>
      </div>
    )
  const parts = file?.files ?? [path]
  return <Checked checked={d.checked.filter((c) => parts.includes(c.path))} repo={file?.repo ?? ''} />
}

function Structure({ of: i }: { of: AiIntegrity | null }) {
  const { t } = useI18n()
  if (!i || i.state === 'unknown') return <Badge>{t('ai.check.unknown')}</Badge>
  if (i.state === 'ok') return <Badge tone="ok">{t('ai.check.ok')}</Badge>
  return <Badge tone="crit">{i.state === 'truncated' ? t('ai.check.truncated', { size: size(i.missing) }) : t('ai.check.scrambled')}</Badge>
}

function Checked({ checked, repo: known }: { checked: AiFileTask['checked']; repo: string }) {
  const { t } = useI18n()
  const [repo, setRepo] = useState(known)
  const [found, setFound] = useState<{ path: string; list: Published }[] | null>(null)
  const [busy, setBusy] = useState(false)
  if (!checked.length) return null
  const settled = checked.every((c) => c.expected)
  const compare = async () => {
    setBusy(true)
    try {
      const all = []
      for (const c of checked) all.push({ path: c.path, list: await api('ai.official', { path: c.path, repo }) })
      setFound(all)
    } catch (e) {
      setFound(null)
      fail(e)
    }
    setBusy(false)
  }
  const verdict = (c: AiFileTask['checked'][number]) => {
    const published = c.expected ? [c.expected] : found?.find((f) => f.path === c.path)?.list.map((p) => p.sha256)
    if (!published) return null
    if (!published.length) return <Badge tone="warn">{t('ai.check.notThere')}</Badge>
    return published.includes(c.sha256) ? <Badge tone="ok">{t('ai.check.same')}</Badge> : <Badge tone="crit">{t('ai.check.differs')}</Badge>
  }
  return (
    <div className="mt-4 rounded-lg bg-track px-4 py-3">
      <ul className="flex flex-col gap-3">
        {checked.map((c) => (
          <li key={c.path}>
            {checked.length > 1 && <div className="mb-1 truncate text-[12.5px] text-mute">{fileName(c.path)}</div>}
            <div className="flex flex-wrap gap-x-2 gap-y-3">
              <Structure of={c.integrity} />
              {verdict(c)}
            </div>
            <div className="flush-end mt-1.5 flex items-center gap-1 text-[12px] text-mute">
              <span className="shrink-0">SHA-256</span>
              <span className="selectable min-w-0 flex-1 truncate font-mono">{c.sha256}</span>
              <IconButton icon={Copy} label={t('ai.common.copy')} onClick={() => void copy(c.sha256, t('ai.common.copied'))} />
            </div>
          </li>
        ))}
      </ul>
      {!settled && (
        <form
          className="mt-3 flex items-center gap-2 border-t border-line-soft pt-3"
          onSubmit={(e) => {
            e.preventDefault()
            void compare()
          }}
        >
          <TextInput aria-label={t('ai.check.repo')} placeholder={t('ai.check.repoHint')} value={repo} onChange={(e) => setRepo(e.target.value)} className="min-w-0 flex-1" />
          <Button type="submit" busy={busy} disabled={!repo.includes('/')} tip={t('ai.check.compareTip')}>
            {t('ai.check.compare')}
          </Button>
        </form>
      )}
      <p className="mt-2 text-[12.5px] text-mute">{settled ? t('ai.check.settled') : t('ai.check.explain')}</p>
    </div>
  )
}
