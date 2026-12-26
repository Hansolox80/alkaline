import { Download, ExternalLink, Info, Play, X } from 'lucide-react'
import { useState } from 'react'
import { Badge, Button, Card, IconButton, Note, Select, TextInput } from '@/components/ui'
import { useI18n } from '@/i18n'
import { openExternal } from '@/lib/app'
import { fail } from '@/lib/fail'
import { api } from '@/lib/ipc'
import { go } from '@/lib/nav'
import type { AiRuntime, AiRuntimes, AiRuntimeTest, RuntimeId } from '@/types/ai'
import { wait } from './format'
import { choices, doing, setRuntimes, stateOf, useRuntime, useRuntimes } from './runtimes'
import { canChat, Field, useModels } from './shared'
import { useLiveRuntimes } from './targets'

/**
 * The engine in use, at the top of the screens that need one: which it is, how it is and, at a click, where it answers.
 * `locked` = something here depends on it now.
 */
export function RuntimeBar({ memory = true, locked = false }: { memory?: boolean; locked?: boolean }) {
  const { t } = useI18n()
  useLiveRuntimes(4000)
  const all = useRuntimes()
  const r = useRuntime()
  const [busy, setBusy] = useState(false)
  const [open, setOpen] = useState(false)
  const run = async (work: () => Promise<AiRuntimes>) => {
    setBusy(true)
    try {
      setRuntimes(await work())
    } catch (e) {
      fail(e)
    }
    setBusy(false)
  }
  // Without an address or without the key, there's nothing else to do here.
  const typing = r !== null && r.id !== 'llama' && (open || r.state === 'locked' || (r.id === 'custom' && !r.address))
  const line = r ? doing(t, r, memory) : ''
  return (
    <Card>
      <div className="flex min-h-9 flex-wrap items-center gap-x-4 gap-y-2">
        <h2 className="flex items-center gap-2 text-[15px] font-semibold">
          {t('ai.rt.label')}
          <span tabIndex={0} role="note" aria-label={t('ai.rt.about')} data-tip={t('ai.rt.about')} className="text-faint hover:text-mute">
            <Info size={14} aria-hidden />
          </span>
        </h2>
        <Select
          label={t('ai.rt.label')}
          // As wide as the longest name of the list.
          className="min-w-64"
          disabled={!all || busy || locked}
          value={all?.chosen ?? ''}
          onChange={(id) => {
            setOpen(false)
            void run(() => api('ai.setRuntime', { id: (id || null) as RuntimeId | null }))
          }}
          options={all ? choices(t, all) : [{ value: '', label: t('ai.rt.auto') }]}
        />
        {r && <Badge tone={r.state === 'on' || (r.id === 'llama' && r.installed) ? 'ok' : r.state === 'off' ? 'neutral' : 'warn'}>{stateOf(t, r)}</Badge>}
        {/* In a narrow window, in a line of its own. */}
        <span className="flush-end order-last flex h-9 min-w-0 basis-full items-center gap-1 text-[13px] text-mute xl:order-none xl:flex-1 xl:basis-0">
          <span className="num truncate" data-tip={line || undefined}>
            {line}
          </span>
          {memory && r?.frees && r.loaded.length > 0 && (
            <IconButton
              icon={X}
              label={r.loaded.length > 1 ? t('ai.rt.unloadAll') : t('ai.rt.unload', { name: r.loaded[0]!.name })}
              disabled={busy || locked}
              onClick={() => void run(() => api('ai.unload', { id: r.id }))}
            />
          )}
        </span>
        <span className="flush-end ml-auto flex items-center gap-2">
          {r?.state === 'off' && r.starts && (
            <Button icon={Play} busy={busy} onClick={() => void run(() => api('ai.startRuntime', { id: r.id }))}>
              {t('ai.rt.start')}
            </Button>
          )}
          {r && r.id !== 'llama' && (
            <Button variant="ghost" aria-expanded={typing} onClick={() => setOpen(!open)}>
              {t('ai.rt.connection')}
            </Button>
          )}
        </span>
      </div>
      {all && <Missing r={r} />}
      {r?.remote && r.state === 'on' && <p className="mt-3 text-[13px] text-mute">{t('ai.rt.remote')}</p>}
      {typing && <Connection key={r.id} r={r} onSave={(args) => run(() => api('ai.saveRuntime', { id: r.id, ...args }))} />}
    </Card>
  )
}

/** What is missing for the engine to answer, with the way to solve it. */
function Missing({ r }: { r: AiRuntime | null }) {
  const { t } = useI18n()
  if (r?.id === 'llama' && !r.help) return <Files />
  if (r && !r.help) return null
  const install = (
    <Button size="sm" icon={Download} onClick={() => go('ai.engines', 'builds')}>
      {r ? t('comp.install') : 'llama.cpp'}
    </Button>
  )
  // Nobody is pushed to one of them: any of the three is enough.
  const action = !r ? (
    <span className="flex flex-wrap gap-2">
      <Website url="https://ollama.com/download" name="Ollama" />
      <Website url="https://lmstudio.ai" name="LM Studio" />
      {install}
    </span>
  ) : r.id === 'llama' ? (
    install
  ) : r.state === 'on' ? (
    <SeeModels />
  ) : (
    !r.installed && r.page && <Website url={r.page} name={r.name} />
  )
  return (
    <div className="mt-3">
      <Note action={action}>{r ? r.help : t('ai.rt.none')}</Note>
    </div>
  )
}

/** llama.cpp opens files, and this PC may have none yet. */
function Files() {
  const { t } = useI18n()
  const scan = useModels()
  const none = (scan.data?.at ?? 0) > 0 && !scan.running && !scan.data!.items.some(canChat)
  if (!none) return null
  return (
    <div className="mt-3">
      <Note action={<SeeModels />}>{t('ai.need.model')}</Note>
    </div>
  )
}

function SeeModels() {
  const { t } = useI18n()
  return (
    <Button size="sm" onClick={() => go('ai.models')}>
      {t('ai.need.modelGo')}
    </Button>
  )
}

const Website = ({ url, name }: { url: string; name: string }) => (
  <Button size="sm" icon={ExternalLink} onClick={() => void openExternal(url)}>
    {name}
  </Button>
)

function Connection({ r, onSave }: { r: AiRuntime; onSave: (args: { address?: string; key?: string }) => Promise<void> }) {
  const { t } = useI18n()
  const before = r.typed ? (r.address ?? '') : ''
  const [address, setAddress] = useState(before)
  // The saved key never comes back to the screen. `null` = as it was.
  const [key, setKey] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [result, setResult] = useState<AiRuntimeTest | null>(null)
  const changed = address.trim() !== before || key !== null
  const test = async () => {
    setBusy(true)
    setResult(null)
    const args = { ...(address.trim() !== before && { address: address.trim() }), ...(key !== null && { key: key.trim() }) }
    try {
      setResult(await api('ai.testRuntime', { id: r.id, ...args }))
      // An address that doesn't answer now may be of a PC that is off, so it's saved all the same.
      if (changed) {
        await onSave(args)
        setKey(null)
      }
    } catch (e) {
      fail(e)
    }
    setBusy(false)
  }
  return (
    <form
      className="mt-4 border-t border-line-soft pt-4"
      onSubmit={(e) => {
        e.preventDefault()
        void test()
      }}
    >
      <div className="flex flex-wrap items-end gap-x-4 gap-y-3">
        <Field label={t('ai.rt.address')} className="max-w-80 min-w-52 flex-1">
          <TextInput aria-label={t('ai.rt.address')} className="num w-full" maxLength={200} placeholder={r.usual ?? '127.0.0.1:8080'} value={address} onChange={(e) => setAddress(e.target.value)} />
        </Field>
        <Field label={t('ai.rt.key')} className="max-w-80 min-w-52 flex-1">
          <TextInput type="password" autoComplete="off" aria-label={t('ai.rt.key')} className="w-full" maxLength={400} placeholder={r.hasKey ? t('ai.rt.keySaved') : t('ai.rt.keyHint')} value={key ?? ''} onChange={(e) => setKey(e.target.value || null)} />
        </Field>
        {/* Together, so that the one without edges is never the first of a line. */}
        <span className="flex gap-2">
          <Button type="submit" busy={busy}>
            {changed ? t('ai.rt.saveTest') : t('ai.rt.test')}
          </Button>
          {r.hasKey && (
            <Button variant="ghost" disabled={busy} onClick={() => void onSave({ key: '' })}>
              {t('ai.rt.forget')}
            </Button>
          )}
        </span>
      </div>
      <p role="status" className={result && !result.ok ? 'mt-3 text-[13px] text-warn' : 'mt-3 text-[13px] text-mute'}>
        {!result ? t('ai.rt.addressHint') : result.ok ? t('ai.rt.works', { address: result.address ?? '', time: result.latency === null ? '—' : wait(t, result.latency), count: result.models }) : result.problem}
      </p>
    </form>
  )
}
