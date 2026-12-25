import { Copy } from 'lucide-react'
import { useEffect, useState } from 'react'
import { Button, Card, cn, ErrorNote, IconButton, Loading, Page, Segmented, Select, Stat, TextArea } from '@/components/ui'
import { useI18n } from '@/i18n'
import { copy } from '@/lib/copy'
import { num } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { go } from '@/lib/nav'
import { createStore, useStore } from '@/lib/store'
import type { Commands } from '@/types/ipc'
import { ArenaView } from './Arena'
import { wait } from './BenchViews'
import { ChatView } from './Chat'
import { DiagnosisView } from './Diagnosis'
import { cacheName, Code, Field, kilo, ModelSelect, Needs, useAiSettings, useEngine } from './shared'

const VIEWS = ['chat', 'arena', 'diagnosis', 'commands', 'tokens'] as const
const view = createStore<(typeof VIEWS)[number]>('chat')

export default function PlaygroundPage() {
  const { t } = useI18n()
  const v = useStore(view)
  return (
    <Page title={t('ai.play.title')} subtitle={t('ai.play.subtitle')}>
      <Segmented label={t('ai.play.views')} className="flex-wrap self-start" value={v} onChange={view.set} options={VIEWS.map((id) => ({ value: id, label: t(`ai.play.${id}`) }))} />
      {v === 'chat' && <ChatView />}
      {v === 'arena' && <ArenaView />}
      {v === 'diagnosis' && <DiagnosisView onSent={() => view.set('chat')} />}
      {v === 'commands' && <CommandsView />}
      {v === 'tokens' && <TokensView />}
    </Page>
  )
}

function CommandsView() {
  const { t } = useI18n()
  const settings = useAiSettings()
  const engine = useEngine()
  const [model, setModel] = useState<string | null>(null)
  const path = model ?? settings?.server.model ?? null
  const o = settings?.server
  const options = o && path ? { ...o, model: path, ...(path !== o.model && { gpuLayers: null, cpuMoe: null }) } : undefined
  const q = useApi('ai.commands', options && { options }, { enabled: Boolean(options) && engine.ready })
  const c = q.data
  const l = c?.launch
  const why = l && [
    l.gpuLayers === 0 ? t('ai.cmd.layersNone') : l.gpuLayers >= l.layers ? t('ai.cmd.layersAll', { total: l.layers }) : t('ai.cmd.layersSome', { n: l.gpuLayers, total: l.layers }),
    l.cpuMoe > 0 && t('ai.cmd.moe', { n: l.cpuMoe }),
    t('ai.cmd.threads', { n: l.threads, batch: l.batchThreads }),
    l.flash ? t('ai.cmd.flash', { format: cacheName(l.cache) }) : t('ai.cmd.noFlash'),
  ]
  return (
    <Card title={t('ai.cmd.title')} subtitle={t('ai.cmd.about')}>
      <div className="flex flex-col gap-5">
        <Needs engine={engine} />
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
            <div className="grid items-start gap-5 xl:grid-cols-2">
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
    <div className="min-w-0">
      <div className="mb-1.5 flex items-end justify-between gap-3">
        <div className="min-w-0">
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
const WINDOWS = [2048, 4096, 8192, 16384, 32768, 65536, 131072]
const pasted = createStore('')

function TokensView() {
  const { t } = useI18n()
  const text = useStore(pasted)
  const [count, setCount] = useState<Count | null>(null)
  const [own, setOwn] = useState<number | null>(null)
  const settings = useAiSettings()
  const runs = useApi('ai.runs')
  useEffect(() => {
    let alive = true
    const timer = setTimeout(() => void api('ai.tokens', { text }).then((r) => alive && setCount(r), () => undefined), 300)
    return () => {
      alive = false
      clearTimeout(timer)
    }
  }, [text])
  const context = own ?? count?.context ?? settings?.server.context ?? 8192
  const n = count?.tokens ?? 0
  const share = n / context
  // Reading speed of the last benchmark with the model of the server.
  const model = settings?.server.model
  const speed = (runs.data ?? []).findLast((r) => r.speed.pp512 !== null && model?.includes(r.model))?.speed.pp512
  return (
    <Card title={t('ai.tok.title')} subtitle={t('ai.tok.about')}>
      <div className="grid gap-7 lg:grid-cols-[minmax(0,1fr)_300px]">
        <TextArea aria-label={t('ai.tok.placeholder')} placeholder={t('ai.tok.placeholder')} className="h-[400px]" value={text} onChange={(e) => pasted.set(e.target.value)} />
        <div className="flex flex-col gap-5">
          <div className="grid grid-cols-2 gap-x-4 gap-y-4">
            <Stat label={t('ai.tok.tokens')} value={num(n)} size="lg" />
            <Stat label={t('ai.tok.perWord')} value={count && count.words > 0 ? num(n / count.words, 2) : '—'} size="lg" />
            <Stat label={t('ai.tok.words')} value={num(count?.words ?? 0)} />
            <Stat label={t('ai.tok.letters')} value={num(count?.letters ?? 0)} />
          </div>
          <Field label={t('ai.tok.window')}>
            <Select label={t('ai.tok.window')} className="w-full" value={context} onChange={setOwn} options={[...new Set([...WINDOWS, context])].sort((a, b) => a - b).map((v) => ({ value: v, label: kilo(v) }))} />
          </Field>
          <div>
            <div role="meter" aria-label={t('ai.tok.window')} aria-valuemin={0} aria-valuemax={context} aria-valuenow={Math.min(n, context)} className="flex h-6 overflow-hidden rounded-lg border border-line bg-track">
              <span className={cn('h-full', share > 1 ? 'bg-crit' : share > 0.8 ? 'bg-warn' : 'bg-fill-2')} style={{ width: `${Math.min(100, share * 100)}%` }} />
            </div>
            <div className="num mt-2 text-[13px]">{t('ai.tok.taken', { pct: num(share * 100, share < 0.1 ? 1 : 0) })}</div>
            <div className={cn('num text-[13px]', share > 1 ? 'text-crit' : 'text-mute')}>{share > 1 ? t('ai.tok.over', { n: num(n - context) }) : t('ai.tok.room', { n: num(context - n) })}</div>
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
