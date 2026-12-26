import { ArrowRight, Check, ExternalLink, Lock, Minus, RotateCw, TriangleAlert } from 'lucide-react'
import { useState } from 'react'
import { ask, Badge, Button, Card, cn, KV, Note, Page, Resolve } from '@/components/ui'
import { t, useI18n } from '@/i18n'
import { openExternal, useApp } from '@/lib/app'
import { fail } from '@/lib/fail'
import { isoDate } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { elevate, go, intentStore } from '@/lib/nav'
import type { BiosInfo } from '@/types/ipc'
import { isRaptorDesktop, topics, type Topic, type TopicId } from './guide'

export default function BiosPage() {
  const { t } = useI18n()
  const q = useApi('bios.info')
  return (
    <Page title={t('nav.bench.bios.title')} subtitle={t('bios.subtitle')} action={q.data && <Restart d={q.data} />}>
      <Resolve q={q}>{(d) => <Body d={d} />}</Resolve>
    </Page>
  )
}

function Restart({ d }: { d: BiosInfo }) {
  const { t } = useI18n()
  const elevated = useApp()?.elevated ?? false
  const [busy, setBusy] = useState(false)
  if (d.uefi === false) return null
  const run = async () => {
    if (!elevated) return elevate()
    const ok = await ask({
      title: t('bios.restartTitle'),
      body: t('bios.restartBody'),
      confirm: t('bios.restartNow'),
      danger: true,
    })
    if (!ok) return
    setBusy(true)
    await api('bios.restart').catch(fail)
    setBusy(false)
  }
  return (
    <Button icon={elevated ? RotateCw : Lock} busy={busy} tip={elevated ? undefined : t('sensor.adminTip')} onClick={() => void run()}>
      {t('bios.restart')}
    </Button>
  )
}

/** What the PC reports about each topic: `true` is already right. */
function state(id: TopicId, d: BiosInfo): { on: boolean | null; text: string } | null {
  if (id === 'xmp' && d.ram) return { on: d.ram.current >= d.ram.rated, text: t('bios.ramSpeed', { now: d.ram.current, rated: d.ram.rated }) }
  if (id === 'rebar' && d.rebar.length) {
    const known = d.rebar.filter((r) => r.on !== null)
    if (!known.length) return { on: null, text: t('eco.notReported') }
    const on = known.every((r) => r.on)
    return { on, text: on ? t('bios.active') : t('bios.inactive') }
  }
  return null
}

function Body({ d }: { d: BiosInfo }) {
  const { t } = useI18n()
  const list = topics(d)
  const [open, setOpen] = useState<TopicId>(() => {
    const asked = intentStore.get()
    intentStore.set(null)
    return list.find((x) => x.id === asked)?.id ?? list.find((x) => state(x.id, d)?.on === false)?.id ?? 'before'
  })
  const topic = list.find((x) => x.id === open)!
  return (
    <>
      <Card title={t('bios.yourPc')}>
        <KV
          cols={2}
          rows={[
            [d.notebook ? t('common.model') : t('bios.board'), d.notebook ? (d.system ?? d.board) : (d.board ?? d.system)],
            [t('bios.key'), d.key ? <Key key="k" d={d} /> : t('bios.keyUnknown')],
            [t('bios.version'), d.version && d.date ? t('bios.versionFrom', { version: d.version, date: isoDate(d.date) }) : (d.version ?? (d.date && isoDate(d.date)))],
            [t('bios.cpu'), d.cpu],
            [t('bios.bootMode'), d.uefi === null ? null : d.uefi ? 'UEFI' : t('bios.legacy')],
            ['Secure Boot', d.secureBoot === null ? null : d.secureBoot ? t('bios.active') : t('bios.inactive')],
          ]}
        />
      </Card>
      {isRaptorDesktop(d) && (
        <Note
          tone="warn"
          icon={TriangleAlert}
          action={
            <Button size="sm" icon={ExternalLink} onClick={() => void openExternal('https://community.intel.com/t5/Processors/Intel-Core-13th-and-14th-Gen-Vmin-Shift-Instabilty-Update-New/m-p/1686948')}>
              {t('bios.intelNotice')}
            </Button>
          }
        >
          {t('bios.raptor', { yours: d.microcode ? t('bios.microcode', { v: d.microcode }) : '' })}
        </Note>
      )}
      <div className="grid gap-5 lg:grid-cols-[260px_minmax(0,1fr)]">
        <nav aria-label={t('bios.topics')} className="card-surface flex flex-col p-2">
          {list.map((x) => {
            const s = state(x.id, d)
            return (
              <button
                key={x.id}
                type="button"
                aria-current={x.id === open}
                onClick={() => setOpen(x.id)}
                className={cn('flex items-center gap-3 rounded-lg px-3 py-2.5 text-left', x.id === open ? 'bg-pill' : 'hover:bg-pill-hover')}
              >
                <span className="min-w-0 flex-1">
                  <span className="block font-medium">{x.title}</span>
                  {s && <span className="num block text-[12.5px] text-mute">{s.text}</span>}
                </span>
                {s && s.on !== null && (s.on ? <Check size={15} className="shrink-0 text-ok-2" aria-label={t('bios.right')} /> : <Minus size={15} className="shrink-0 text-warn" aria-label={t('bios.canImprove')} />)}
              </button>
            )
          })}
        </nav>
        <Article key={topic.id} topic={topic} s={state(topic.id, d)} />
      </div>
    </>
  )
}

function Key({ d }: { d: BiosInfo }) {
  return (
    // The key is taller than a line of text, and its row isn't taller than the others.
    <span className="-my-1 inline-flex items-center gap-2">
      {d.key!.how && <span className="text-mute">{d.key!.how}</span>}
      <kbd className="rounded-md border border-line-strong bg-track px-2 py-0.5 font-sans text-[12.5px] leading-4 font-medium">{d.key!.key}</kbd>
    </span>
  )
}

function Article({ topic, s }: { topic: Topic; s: ReturnType<typeof state> }) {
  const { t } = useI18n()
  return (
    <Card title={topic.title} action={s && s.on !== null && <Badge tone={s.on ? 'ok' : 'warn'}>{s.text}</Badge>}>
      <div className="flex max-w-[72ch] flex-col gap-5">
        <p>{topic.what}</p>
        <p className="text-mute">{topic.gain}</p>
        <section>
          <h3 className="mb-2 font-medium">{t('bios.steps')}</h3>
          <ol className="flex flex-col gap-2.5">
            {topic.steps.map((x, i) => (
              <li key={x} className="flex gap-3">
                <span className="num grid size-6 shrink-0 place-items-center rounded-full border border-line bg-track text-[12px] text-mute">{i + 1}</span>
                <span>{x}</span>
              </li>
            ))}
          </ol>
        </section>
        <section>
          <h3 className="mb-2 font-medium">{t('bios.care')}</h3>
          <ul className="flex flex-col gap-2 text-mute">
            {topic.care.map((x) => (
              <li key={x} className="flex gap-3">
                <span className="mt-[9px] size-1 shrink-0 rounded-full bg-fill" aria-hidden />
                <span>{x}</span>
              </li>
            ))}
          </ul>
        </section>
        {(topic.check || topic.links) && (
          <div className="flex flex-wrap items-center gap-3 border-t border-line-soft pt-4">
            {topic.check && (
              <>
                <span className="mr-auto text-[13px] text-mute">{topic.check.text}</span>
                <Button size="sm" icon={ArrowRight} onClick={() => go(topic.check!.tab)}>
                  {topic.check.label}
                </Button>
              </>
            )}
            {topic.links?.map((l) => (
              <Button key={l.url} size="sm" icon={ExternalLink} onClick={() => void openExternal(l.url)}>
                {l.label}
              </Button>
            ))}
          </div>
        )}
      </div>
    </Card>
  )
}
