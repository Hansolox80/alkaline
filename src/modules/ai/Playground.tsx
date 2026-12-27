import { Copy } from 'lucide-react'
import { useEffect, useState } from 'react'
import { Button, Card, cn, ErrorNote, IconButton, Loading, Page, Segmented, Select, Stat, Stats, TextArea } from '@/components/ui'
import { useI18n } from '@/i18n'
import { copy } from '@/lib/copy'
import { num } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { go } from '@/lib/nav'
import { createStore, useStore } from '@/lib/store'
import type { AiRun } from '@/types/ai'
import type { Commands } from '@/types/ipc'
import { ArenaView } from './Arena'
import { ChatView } from './Chat'
import { DiagnosisView } from './Diagnosis'
import { cacheName, kilo, wait } from './format'
import { RuntimeBar } from './RuntimeBar'
import { firstOf, useRuntime } from './runtimes'
import { Code, CONTEXTS, Field, ModelSelect, useAiSettings } from './shared'
import { PLAY, playing, useTalking } from './talk'

export default function PlaygroundPage() {
  const { t } = useI18n()
  const v = useStore(playing)
  const talking = useTalking()
  return (
    <Page title={t('ai.play.title')} subtitle={t('ai.play.subtitle')} fill={v === 'chat'}>
      <RuntimeBar locked={talking} />
      <Segmented label={t('ai.play.views')} className="flex-wrap self-start" value={v} onChange={playing.set} options={PLAY.map((id) => ({ value: id, label: t(`ai.play.${id}`) }))} />
      {v === 'chat' && <ChatView />}
      {v === 'arena' && <ArenaView />}
      {v === 'diagnosis' && <DiagnosisView onSent={() => playing.set('chat')} />}
      {v === 'commands' && <CommandsView />}
      {v === 'tokens' && <TokensView />}
    </Page>
  )
}

/** The commands are for whoever opens a file by hand: they don't depend on the engine in use. */
function CommandsView() {
  const { t } = useI18n()
  const settings = useAiSettings()
  const [model, setModel] = useState<string | null>(null)
  const path = model ?? settings?.server.model ?? null
  const o = settings?.server
  const options = o && path ? { ...o, model: path, ...(path !== o.model && { gpuLayers: null, cpuMoe: null }) } : undefined
  const q = useApi('ai.commands', options && { options }, { enabled: Boolean(options) })
  const c = q.data
  const l = c?.launch
  const why = l && [
    l.gpuLayers === 0 ? t('ai.cmd.layersNone') : l.gpuLayers >= l.layers ? t('ai.cmd.layersAll', { total: l.layers }) : t('ai.cmd.layersSome', { n: l.gpuLayers, total: l.layers }),
    l.cpuMoe > 0 && t('ai.cmd.moe', { n: l.cpuMoe }),
    t('ai.cmd.threads', { n: l.threads, batch: l.batchThreads }),
    l.flash ? t('ai.cmd.flash', { format: cacheName(l.cache) }) : t('ai.cmd.noFlash'),
  ]
  return (
    <Card title={t('ai.cmd.title')} info={t('ai.cmd.about')}>
      <div className="flex flex-col gap-5">
        <Field label={t('ai.calc.model')} className="max-w-xl">
          <ModelSelect label={t('ai.calc.model')} value={path} onChange={setModel} />
        </Field>
        {q.error && <ErrorNote error={q.error} onRetry={() => void q.refresh()} />}
        {!c && !q.error && q.loading && <Loading />}
        {c && !q.error && (
          <>
            <div className="rounded-lg bg-track px-4 py-3 text-[13px]">
              <div className="mb-1.5 font-medium">{t('ai.cmd.why')}</div>
              <ul className="flex flex-col gap-1 text-mute">{why && why.map((w) => w && <li key={w}>{w}</li>)}</ul>
              <div className="mt-2 flex items-center justify-between gap-4 border-t border-line-soft pt-2 text-mute">
                {t('ai.cmd.options')}
                <Button size="sm" onClick={() => go('ai.engines')}>
                  {t('nav.ai.engines.title')}
                </Button>
              </div>
            </div>
            <div className="grid gap-5 xl:grid-cols-2">
              <Command name="llama-server" about={t('ai.cmd.server')} text={c.server} />
              <Command name="llama-cli" about={t('ai.cmd.cli')} text={c.cli} />
              <Command name="Ollama Modelfile" about={t('ai.cmd.modelfile')} text={c.modelfile} />
              <Command name="Ollama" about={t('ai.cmd.ollama')} text={c.ollama} />
            </div>
          </>
        )}
      </div>
    </Card>
  )
}

function Command({ name, about, text }: { name: string; about: string; text: string }) {
  const { t } = useI18n()
  return (
    <div className="row-span-2 grid min-w-0 grid-cols-1 grid-rows-subgrid gap-y-1.5">
      <div className="flush-end flex items-end justify-between gap-3">
        <div className="min-w-0 self-start">
          <div className="font-medium">{name}</div>
          <div className="text-[12.5px] text-mute">{about}</div>
        </div>
        <IconButton icon={Copy} label={t('ai.common.copy')} onClick={() => void copy(text, t('ai.common.copied'))} />
      </div>
      <Code>{text}</Code>
    </div>
  )
}

type Count = Commands['ai.tokens']['res']
const pasted = createStore('')

function TokensView() {
  const { t } = useI18n()
  const text = useStore(pasted)
  const [count, setCount] = useState<Count | null>(null)
  const [own, setOwn] = useState<number | null>(null)
  const settings = useAiSettings()
  const runs = useApi('ai.runs')
  const r = useRuntime()
  // The model of the active engine counts, in the programs that know how to.
  const model = r && r.id !== 'llama' ? firstOf(r)?.model : null
  const id = r?.id
  useEffect(() => {
    let alive = true
    const args = { text, ...(id && model && { to: { runtime: id, model } }) }
    const timer = setTimeout(() => void api('ai.tokens', args).then((c) => alive && setCount(c), () => undefined), 300)
    return () => {
      alive = false
      clearTimeout(timer)
    }
  }, [text, id, model])
  const context = own ?? count?.context ?? settings?.server.context ?? 8192
  const n = count?.tokens ?? 0
  const share = n / context
  // Reading speed of the last benchmark with the same model.
  const same = (x: AiRun) => (model ? x.runtime === id && x.model === model : x.runtime === null && settings?.server.model?.includes(x.model))
  const speed = (runs.data ?? []).findLast((x) => x.speed.pp512 !== null && same(x))?.speed.pp512
  return (
    <Card title={t('ai.tok.title')} info={t('ai.tok.about')}>
      <div className="grid gap-7 lg:grid-cols-[minmax(0,1fr)_300px]">
        <TextArea aria-label={t('ai.tok.placeholder')} placeholder={t('ai.tok.placeholder')} className="h-[400px]" value={text} onChange={(e) => pasted.set(e.target.value)} />
        <div className="flex flex-col gap-5">
          <Stats className="grid-cols-2">
            <Stat label={t('ai.tok.tokens')} value={num(n)} size="lg" />
            <Stat label={t('ai.tok.perWord')} value={count && count.words > 0 ? num(n / count.words, 2) : '—'} size="lg" />
            <Stat label={t('ai.tok.words')} value={num(count?.words ?? 0)} />
            <Stat label={t('ai.tok.letters')} value={num(count?.letters ?? 0)} />
          </Stats>
          <Field label={t('ai.tok.window')}>
            <Select label={t('ai.tok.window')} className="w-full" value={context} onChange={setOwn} options={[...new Set([...CONTEXTS, context])].sort((a, b) => a - b).map((v) => ({ value: v, label: kilo(v) }))} />
          </Field>
          <div>
            <div role="meter" aria-label={t('ai.tok.window')} aria-valuemin={0} aria-valuemax={context} aria-valuenow={Math.min(n, context)} className="flex h-6 overflow-hidden rounded-lg border border-line bg-track">
              <span className={cn('h-full', share > 1 ? 'bg-crit' : share > 0.8 ? 'bg-warn' : 'bg-fill-2')} style={{ width: `${Math.min(100, share * 100)}%` }} />
            </div>
            <div className="num mt-2 text-[13px]">{t('ai.tok.taken', { pct: num(share * 100, share < 0.1 ? 1 : 0) })}</div>
            <div className={cn('num text-[13px]', share > 1 ? 'text-crit' : 'text-mute')}>{share > 1 ? t('ai.tok.over', { n: n - context }) : t('ai.tok.room', { n: context - n })}</div>
          </div>
          <p className="text-[12.5px] text-mute">
            {count?.model ? t('ai.tok.exact', { model: count.model }) : t('ai.tok.estimate')}
            {speed && n > 200 ? ` ${t('ai.tok.time', { time: wait(t, (n / speed) * 1000) })}` : ''}
          </p>
        </div>
      </div>
    </Card>
  )
}
