import { Copy, FileText, Image as ImageIcon, KeyRound, Plus, RefreshCw, RotateCcw, Smartphone, X } from 'lucide-react'
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { FirewallNote, QrCode } from '@/components/Lan'
import { ask, Button, Canvas, Card, cn, Fold, Folds, IconButton, KV, Meter, Note, NumberInput, Page, Resolve, Select, Stat, Table, Td, Th, Toggle, Tr } from '@/components/ui'
import { useI18n } from '@/i18n'
import { useApp } from '@/lib/app'
import { copy } from '@/lib/copy'
import { fail } from '@/lib/fail'
import { ago, dateTime, duration, facts, list, mem, money, num, stamp } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { go } from '@/lib/nav'
import { drawPoster, posterPng } from '@/lib/poster'
import { saveFile } from '@/lib/save'
import { useNow } from '@/lib/telemetry'
import { toast } from '@/lib/toast'
import { currencySign } from '@/lib/units'
import type { AiEndpoint, AiPrice, AiPrices, AiSavings, AiServer, AiShare } from '@/types/ai'
import type { Commands } from '@/types/ipc'
import { cost } from './BenchViews'
import { kilo, tokens, wait } from './format'
import { posterOf } from './poster'
import { bound, unread } from './runs'
import { RuntimeBar } from './RuntimeBar'
import { SERVERS, useRuntime, useRuntimes } from './runtimes'
import { AiTerm, Code, saveAi, setAi, useAiSettings } from './shared'

export default function ApiPage() {
  const { t } = useI18n()
  const server = useApi('ai.server', undefined, { every: 1000 })
  const own = useRuntimes()?.rows.find((r) => r.id === 'llama')
  const s = server.data
  return (
    <Page title={t('ai.api.title')} subtitle={t('ai.api.subtitle')}>
      <RuntimeBar />
      <Endpoints own={s?.launch?.port ?? null} />
      <Share />
      <Folds>
        {/* Without llama.cpp, this server can't be on. */}
        {(own?.installed || (s && s.phase !== 'off')) && (
          <Fold id="live" title={t('ai.live.title')} hint={s?.phase === 'ready' ? s.launch?.name : t('ai.live.hint')}>
            <Live s={s} />
          </Fold>
        )}
        <Fold id="savings" title={t('ai.save.title')} hint={t('ai.save.hint')}>
          <Savings />
        </Fold>
        <Fold id="ai-ports" title={t('ai.ends.more')} hint={t('ai.ends.moreHint')}>
          <Ports />
        </Fold>
        <Fold id="ai-card" title={t('ai.card.title')} hint={t('ai.card.hint')}>
          <Shareable />
        </Fold>
      </Folds>
    </Page>
  )
}

const OpenEngines = () => {
  const { t } = useI18n()
  return (
    <Button size="sm" onClick={() => go('ai.engines')}>
      {t('nav.ai.engines.title')}
    </Button>
  )
}

// ---------------------------------------------------------------- servers

function Endpoints({ own }: { own: number | null }) {
  const { t } = useI18n()
  const q = useApi('ai.endpoints', undefined, { every: 5000 })
  return (
    <Card title={t('ai.ends.title')} info={t('ai.ends.about')} action={<IconButton icon={RefreshCw} label={t('ai.common.again')} onClick={() => void q.refresh()} />}>
      <Resolve q={q}>
        {(list) =>
          list.length === 0 ? (
            <p className="text-[13px] text-mute">{t('ai.ends.none')}</p>
          ) : (
            <Table>
              <thead>
                <tr>
                  <Th>{t('ai.ends.server')}</Th>
                  <Th>{t('ai.ends.address')}</Th>
                  <Th>{t('ai.ends.health')}</Th>
                  <Th>{t('ai.ends.memory')}</Th>
                </tr>
              </thead>
              <tbody>
                {list.map((e) => (
                  <Endpoint key={e.port} e={e} own={e.port === own} />
                ))}
              </tbody>
            </Table>
          )
        }
      </Resolve>
    </Card>
  )
}

function Endpoint({ e, own }: { e: AiEndpoint; own: boolean }) {
  const { t } = useI18n()
  const url = `http://127.0.0.1:${e.port}${e.chats ? '/v1' : ''}`
  const name = e.kind === 'other' ? (e.process ?? t('ai.ends.odd')) : e.kind === 'openai' ? (e.process ?? SERVERS.openai) : SERVERS[e.kind]
  return (
    <Tr>
      <Td className="max-w-52">
        <span className="flex items-baseline gap-2">
          <span className="min-w-0 truncate">{name}</span>
          <span className="num shrink-0 text-[13px] text-mute">{facts([own && t('ai.ends.own'), e.version])}</span>
        </span>
      </Td>
      <Td>
        <span className="inline-flex items-center gap-1">
          <span className="num selectable">{`127.0.0.1:${e.port}`}</span>
          <IconButton icon={Copy} label={t('ai.server.copyUrl')} onClick={() => void copy(url, t('ai.common.copied'))} />
        </span>
      </Td>
      <Td className="num whitespace-nowrap text-mute">{!e.healthy ? '—' : e.latency === null ? t('ai.server.ready') : wait(t, e.latency)}</Td>
      <Td className="w-full max-w-0">
        <span className={cn('num block truncate', !e.loaded.length && 'text-mute')}>
          {!e.healthy ? (
            <span data-tip={t('ai.ends.oddTip')}>{t('ai.ends.odd')}</span>
          ) : e.loaded.length ? (
            list(e.loaded.map((l) => facts([l.name, l.vram ? t('ai.ends.vram', { size: mem(l.vram) }) : l.size && mem(l.size), l.context && t('ai.ends.context', { n: kilo(l.context) })])))
          ) : e.models.length ? (
            t('ai.ends.models', { count: e.models.length })
          ) : (
            t('ai.ends.empty')
          )}
        </span>
      </Td>
    </Tr>
  )
}

/** Ports that the person added to the usual ones. */
function Ports() {
  const { t } = useI18n()
  const settings = useAiSettings()
  const [port, setPort] = useState(8000)
  if (!settings) return null
  const save = (ports: number[]) => saveAi({ ports })
  return (
    <div className="flex flex-wrap items-center gap-2">
      {settings.ports.map((p) => (
        <span key={p} className="num inline-flex h-9 items-center gap-1 rounded-lg border border-line bg-pill pr-1 pl-3 text-[13px]">
          {p}
          <IconButton icon={X} label={t('ai.ends.remove', { port: p })} onClick={() => void save(settings.ports.filter((x) => x !== p))} />
        </span>
      ))}
      <NumberInput label={t('ai.ends.more')} width="w-24" min={1} max={65535} value={port} onCommit={setPort} />
      <Button icon={Plus} disabled={settings.ports.includes(port)} onClick={() => void save([...settings.ports, port])}>
        {t('ai.ends.add')}
      </Button>
    </div>
  )
}

/** What the server of alkaline is doing now. */
function Live({ s }: { s: AiServer | undefined }) {
  const { t } = useI18n()
  const now = useNow()
  const l = s?.launch
  return (
    <Card title={t('ai.live.title')} info={t('ai.live.about')}>
      {!s || !l || s.phase !== 'ready' ? (
        s && <Note action={<OpenEngines />}>{s.phase === 'loading' ? t('ai.server.loading') : t('ai.live.off')}</Note>
      ) : (
        <>
          <div className="truncate font-medium" data-tip={l.name}>
            {l.name}
          </div>
          <div className="mt-4">
            <div className="mb-1.5 flex items-baseline justify-between gap-4 text-[13px]">
              <AiTerm k="kv" />
              <span className="num">{t('ai.live.kvOf', { used: num(s.live.used), total: num(l.context) })}</span>
            </div>
            <Meter label={t('ai.term.kv.name')} value={s.live.used} max={l.context} tone={s.live.used > l.context * 0.9 ? 'warn' : 'neutral'} />
          </div>
          <KV
            className="mt-4"
            rows={[
              [t('ai.live.requests'), [s.live.active ? t('ai.live.busy') : t('ai.live.free'), s.live.waiting > 0 && t('ai.live.waiting', { count: s.live.waiting })].filter(Boolean).join(', ')],
              [t('ai.live.speed'), s.live.speed === null ? null : tokens(s.live.speed)],
              [t('ai.live.read'), num(s.session.prompt)],
              [t('ai.live.written'), num(s.session.tokens)],
              [t('ai.live.energy'), s.session.measured > 0 ? `${bound(s.session.missing, '≥')}${num(s.session.wh, s.session.wh < 10 ? 2 : 0)} Wh` : null],
              [t('ai.live.uptime'), duration(Math.max(0, now - s.since))],
            ]}
          />
          {unread(s.session.missing).length > 0 && <p className="mt-3 text-[12.5px] text-mute">{t('energy.missing', { list: list(unread(s.session.missing)) })}</p>}
        </>
      )}
    </Card>
  )
}

// ---------------------------------------------------------------- other devices

function Share() {
  const { t } = useI18n()
  const q = useApi('ai.share', undefined, { every: 2000 })
  const [busy, setBusy] = useState(false)
  const run = async (work: () => Promise<unknown>, done?: string) => {
    setBusy(true)
    try {
      await work()
      if (done) toast.ok(done)
    } catch (e) {
      fail(e)
    }
    await q.refresh()
    setBusy(false)
  }
  const set = (args: Commands['ai.setShare']['args'], done?: string) => void run(() => api('ai.setShare', args), done)
  const s = q.data
  return (
    <Card title={t('ai.share.title')} info={t('ai.share.about')} action={<Toggle label={t('ai.share.on')} checked={s?.on ?? false} disabled={busy || !s} onChange={(on) => set({ on })} />}>
      <Resolve q={q}>
        {(s) => (
          <>
            {s.on && <Shared s={s} onAllow={() => void run(() => api('ai.allowShare'), t('remote.allowed'))} />}
            {!s.on && <p className="mb-3 text-[13.5px] text-mute">{t('ai.share.offHint')}</p>}
            <div className={cn('flex flex-wrap items-center justify-between gap-x-6 gap-y-3 text-[13px]', s.on && 'mt-5 border-t border-line-soft pt-4')}>
              <span className="flex items-center gap-3">
                <span className="text-mute">{t('common.port')}</span>
                <NumberInput label={t('common.port')} width="w-24" min={1024} max={65535} value={s.port} disabled={busy} onCommit={(port) => set({ port })} />
              </span>
              {s.on && (
                <Button size="sm" icon={KeyRound} disabled={busy} tip={t('ai.share.renewHint')} onClick={() => set({ renew: true }, t('remote.renewed'))}>
                  {t('remote.renew')}
                </Button>
              )}
            </div>
          </>
        )}
      </Resolve>
    </Card>
  )
}

function Shared({ s, onAllow }: { s: AiShare; onAllow: () => void }) {
  const { t } = useI18n()
  const now = useNow(10_000)
  const runtime = useRuntime()
  const [chosen, setChosen] = useState('')
  const a = s.addresses.find((x) => x.name === chosen) ?? s.addresses[0]
  if (!a) return <Note tone="warn">{t('remote.noLan')}</Note>
  const page = a.url.split('/#')[0] ?? a.url
  return (
    <div className="flex flex-col gap-4">
      <FirewallNote state={s.firewall} onAllow={onAllow} />
      {/* What is missing in the other programs is in the bar at the top. */}
      {runtime?.state !== 'on' && (
        <Note tone="warn" action={runtime?.id === 'llama' && <OpenEngines />}>
          {runtime?.id === 'llama' ? t('ai.share.noModel') : t('ai.share.noEngine')}
        </Note>
      )}
      <div className="grid items-start gap-x-8 gap-y-6 lg:grid-cols-[auto_minmax(0,1fr)] xl:grid-cols-[auto_minmax(0,1fr)_minmax(0,1.1fr)]">
        {a.qr && <QrCode qr={a.qr} label={t('ai.share.qr')} />}
        <Part title={t('ai.share.phone')}>
          <ol className="flex list-decimal flex-col gap-1.5 pl-4 text-[13px] marker:text-mute">
            <li>{t('remote.step1')}</li>
            <li>{t('remote.step2')}</li>
          </ol>
          {s.addresses.length > 1 && <Select label={t('remote.connection')} value={a.name} onChange={setChosen} options={s.addresses.map((x) => ({ value: x.name, label: x.name }))} className="mt-3 w-full" />}
          <div className="mt-3 flex items-center gap-1 text-[13px]">
            <span className="num selectable min-w-0 truncate text-mute">{page}</span>
            <IconButton icon={Copy} label={t('remote.copy')} onClick={() => void copy(a.url, t('ai.common.copied'))} />
          </div>
          <div className="mt-4 text-[13px] text-mute">{t('ai.share.who')}</div>
          {s.guests.length === 0 ? (
            <p className="mt-1 text-[13px]">{t('ai.share.nobody')}</p>
          ) : (
            <ul className="mt-1.5 flex flex-col gap-1.5 text-[13px]">
              {s.guests.map((g) => (
                <li key={`${g.ip} ${g.device}`} className="flex items-center gap-2">
                  <Smartphone size={15} className="shrink-0 text-mute" aria-hidden />
                  <span className="shrink-0 font-medium">{g.device}</span>
                  <span className="num truncate text-mute">{`${g.ip}, ${t('ai.share.guest', { count: g.questions, when: ago(g.last, now) })}`}</span>
                </li>
              ))}
            </ul>
          )}
        </Part>
        <Part title={t('ai.share.programs')} className="lg:col-span-2 xl:col-span-1">
          <p className="mb-3 text-[13px] text-mute">{t('ai.share.programsHint')}</p>
          <Copyable label={t('ai.ends.address')} text={`${page}/v1`} tip={t('ai.server.copyUrl')} />
          {s.key && <Copyable label={t('ai.share.key')} text={s.key} tip={t('ai.share.copyKey')} />}
        </Part>
      </div>
    </div>
  )
}

function Part({ title, children, className }: { title: string; children: ReactNode; className?: string }) {
  return (
    <div className={cn('min-w-0', className)}>
      <div className="mb-2 font-medium">{title}</div>
      {children}
    </div>
  )
}

function Copyable({ label, text, tip }: { label: string; text: string; tip: string }) {
  const { t } = useI18n()
  return (
    <div className="mt-2.5">
      <div className="flush-end flex items-center justify-between gap-2 text-[13px] text-mute">
        {label}
        <IconButton icon={Copy} label={tip} onClick={() => void copy(text, t('ai.common.copied'))} />
      </div>
      <Code>{text}</Code>
    </div>
  )
}

// ---------------------------------------------------------------- costs

const TIERS = { small: 'ai.save.small', medium: 'ai.save.medium', large: 'ai.save.large' } as const

function Savings() {
  const { t } = useI18n()
  const q = useApi('ai.savings', undefined, { every: 5000 })
  const settings = useAiSettings()
  const reset = async (since: number) => {
    const ok = await ask({ title: t('ai.save.resetTitle'), body: t('ai.save.resetBody', { when: dateTime(since) }), confirm: t('ai.save.resetOk'), danger: true })
    if (!ok) return
    try {
      setAi(await api('ai.resetTotals'))
    } catch (e) {
      fail(e)
    }
    await q.refresh()
  }
  const price = async (tier: keyof typeof TIERS, patch: Partial<AiPrice>) => {
    const now = settings?.cloud
    if (!now) return
    const prices: AiPrices = { ...now, [tier]: { ...now[tier], ...patch } }
    await saveAi({ prices })
    await q.refresh()
  }
  return (
    <Card
      title={t('ai.save.title')}
      info={t('ai.save.about')}
      action={q.data && q.data.totals.since > 0 && <IconButton icon={RotateCcw} label={t('ai.save.reset')} onClick={() => void reset(q.data!.totals.since)} />}
    >
      <Resolve q={q}>
        {(s) => (
          <div className="grid items-start gap-x-10 gap-y-6 xl:grid-cols-[minmax(0,1fr)_minmax(0,2fr)]">
            <Spent s={s} />
            <div className="min-w-0">
              <Table>
                <thead>
                  <tr>
                    <Th>{t('ai.save.tier')}</Th>
                    <Th>{t('ai.save.input')}</Th>
                    <Th>{t('ai.save.output')}</Th>
                    <Th right>{t('ai.save.there')}</Th>
                    <Th right>{t('ai.save.saved')}</Th>
                  </tr>
                </thead>
                <tbody>
                  {s.cloud.map((c) => (
                    <Tr key={c.tier}>
                      <Td className="font-medium">{t(TIERS[c.tier])}</Td>
                      {(['input', 'output'] as const).map((k) => (
                        <Td key={k}>
                          <NumberInput label={`${t(TIERS[c.tier])}: ${t(`ai.save.${k}`)}`} width="w-28" min={0} max={10_000} digits={2} unit={currencySign()} value={c.price[k]} disabled={!settings} onCommit={(v) => void price(c.tier, { [k]: v })} />
                        </Td>
                      ))}
                      <Td right>{cost(c.cost)}</Td>
                      <Td right className={cn('font-medium', c.saved !== null && c.saved > 0 && 'text-ok')}>
                        {c.saved === null ? '—' : c.saved < 0 ? `−${cost(-c.saved, bound(s.totals.missing, '≥'))}` : cost(c.saved, bound(s.totals.missing, '≤'))}
                      </Td>
                    </Tr>
                  ))}
                </tbody>
              </Table>
              {settings && !settings.prices && <p className="mt-3 text-[12.5px] text-mute">{t('ai.save.prices')}</p>}
            </div>
          </div>
        )}
      </Resolve>
    </Card>
  )
}

function Spent({ s }: { s: AiSavings }) {
  const { t } = useI18n()
  const n = s.totals
  const without = unread(n.missing)
  const least = bound(n.missing, '≥')
  if (!n.tokens && !n.prompt) return <p className="text-[13px] text-mute">{t('ai.save.none')}</p>
  return (
    <div className="flex min-w-0 flex-col gap-4">
      <div className="flex flex-wrap gap-x-8 gap-y-4">
        {s.cost !== null && <Stat label={t('ai.save.spent')} value={cost(s.cost, least)} {...(s.kwh !== null && { hint: least + (s.kwh < 1 ? `${num(s.kwh * 1000, s.kwh < 0.01 ? 1 : 0)} Wh` : `${num(s.kwh, 1)} kWh`) })} />}
        {s.perMillion !== null && <Stat label={t('ai.save.perMillion')} value={cost(s.perMillion, least)} hint={t('ai.save.rate', { price: money(s.kwhPrice) })} />}
      </div>
      <Stat size="md" label={t('ai.save.tokens', { when: dateTime(n.since) })} value={num(n.prompt + n.tokens)} hint={t('ai.save.split', { read: num(n.prompt), written: num(n.tokens) })} />
      <p className="text-[13px] text-mute">
        {s.cost === null ? t('ai.save.unknown') : [s.measured < 99.5 && t('ai.save.measured', { pct: num(s.measured) }), without.length > 0 && t('energy.missing', { list: list(without) })].filter(Boolean).join(' ')}
      </p>
      {s.cost !== null && (
        <Button size="sm" variant="ghost" className="flush-left self-start" onClick={() => go('hw.energy')}>
          {t('ai.save.change')}
        </Button>
      )}
    </div>
  )
}

// ---------------------------------------------------------------- picture

function Shareable() {
  const { t, lang } = useI18n()
  const brand = useApp()?.brand.display
  const hw = useApi('ai.hardware')
  const matrix = useApi('ai.matrix')
  const runs = useApi('ai.runs')
  const canvas = useRef<HTMLCanvasElement>(null)
  const [busy, setBusy] = useState(false)
  const card = useMemo(
    () => (brand && hw.data && matrix.data && runs.data ? posterOf(t, { brand, hardware: hw.data, matrix: matrix.data, runs: runs.data }) : null),
    // The texts of the card change with the language.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [brand, hw.data, matrix.data, runs.data, lang],
  )
  useEffect(() => {
    if (card && canvas.current) void drawPoster(canvas.current, card)
  }, [card])
  const save = async () => {
    if (!card) return
    setBusy(true)
    try {
      await saveFile('png', `alkaline_ai_${stamp()}`, await posterPng(card))
    } catch (e) {
      fail(e)
    }
    setBusy(false)
  }
  return (
    <Card title={t('ai.card.title')} info={t('ai.card.about')}>
      <div className="grid items-start gap-x-8 gap-y-5 lg:grid-cols-[minmax(0,1.7fr)_minmax(0,1fr)]">
        <Canvas ref={canvas} width={1600} height={900} role="img" aria-label={t('ai.card.preview')} className="aspect-video w-full rounded-lg border border-line bg-track" />
        <div className="flex flex-col items-start gap-3">
          <Button icon={ImageIcon} variant="primary" busy={busy} disabled={!card} onClick={() => void save()}>
            {t('ai.card.save')}
          </Button>
          <p className="text-[13px] text-mute">{t('ai.card.privacy')}</p>
          <Button icon={FileText} className="mt-2" onClick={() => go('hw.export')}>
            {t('ai.card.report')}
          </Button>
          <p className="text-[13px] text-mute">{t('ai.card.reportHint')}</p>
        </div>
      </div>
    </Card>
  )
}
