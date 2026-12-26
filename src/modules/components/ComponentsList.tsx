import { Check, ChevronDown, Copy, Download, ExternalLink, RefreshCw, RotateCw, ShieldCheck, Square, Trash2 } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { ask, Badge, Button, cn, ErrorNote, IconButton, Loading, Meter, Note, type BadgeTone } from '@/components/ui'
import { useI18n, type PlainKey } from '@/i18n'
import { openExternal, useApp } from '@/lib/app'
import { ended, names, speed, stateOf, summary, taskOf } from '@/lib/components'
import { copy } from '@/lib/copy'
import { fail } from '@/lib/fail'
import { duration, list, rate, size } from '@/lib/format'
import { api } from '@/lib/ipc'
import { useJob } from '@/lib/job'
import { toast } from '@/lib/toast'
import type { Component, ComponentId, ComponentTask } from '@/types/ipc'

const STATE: Record<ReturnType<typeof stateOf>, { label: PlainKey; tone: BadgeTone }> = {
  installed: { label: 'comp.state.installed', tone: 'ok' },
  missing: { label: 'comp.state.missing', tone: 'neutral' },
  optional: { label: 'comp.state.optional', tone: 'neutral' },
  outdated: { label: 'comp.state.outdated', tone: 'warn' },
  restart: { label: 'comp.state.restart', tone: 'warn' },
  blocked: { label: 'comp.state.blocked', tone: 'neutral' },
}

const STEP = {
  queued: 'comp.step.queued',
  downloading: 'comp.step.downloading',
  verifying: 'comp.step.verifying',
  approval: 'comp.step.approval',
  installing: 'comp.step.installing',
} as const satisfies Partial<Record<ComponentTask['step'], PlainKey>>

/**
 * Optional components and drivers, one line each, with a button that installs everything. Used in the settings and in the
 * Setup Wizard.
 */
export default function ComponentsList() {
  const { t } = useI18n()
  const app = useApp()
  const job = useJob('components.status', 'components.install', 'components.stop', 400)
  const [checking, setChecking] = useState(false)
  const s = job.data

  // Tells the result of a queue that this screen saw running.
  const seen = useRef(false)
  useEffect(() => {
    if (!s) return
    if (s.running) {
      seen.current = true
      return
    }
    if (!seen.current) return
    seen.current = false
    const done = names(s, (x) => x.step === 'done')
    const failed = names(s, (x) => x.step === 'failed')
    if (done.length) toast.ok(t('comp.done', { n: done.length, names: list(done) }))
    if (failed.length) toast.error(t('comp.failed', { names: list(failed) }))
  }, [s])

  if (!s) return job.error ? <ErrorNote error={job.error} /> : <Loading />
  const sum = summary(s.items)
  const install = (ids: ComponentId[]) => void job.start({ ids })
  const check = async () => {
    setChecking(true)
    try {
      const now = await api('components.check')
      await job.refresh()
      if (now.online.error) toast.info(t('comp.offline', { why: now.online.error }))
      else toast.ok(t('comp.checked'))
    } catch (e) {
      fail(e)
    } finally {
      setChecking(false)
    }
  }
  const complete = sum.pending.length === 0
  const restart = names(s, (x) => x.restart)

  return (
    <div className="flex flex-col">
      <div className="flex flex-wrap items-center gap-x-5 gap-y-3">
        <div className="min-w-52 flex-1">
          <div className="mb-2 flex items-baseline justify-between gap-3">
            <span className="num font-medium">{t('comp.count', { n: sum.installed, total: sum.total })}</span>
            {sum.pending.length > 0 && !s.running && (
              <span className="num text-[13px] text-mute">
                {t('comp.plan', { size: size(sum.bytes, 0) })} {sum.admin && !app?.elevated && t('comp.once')}
              </span>
            )}
          </div>
          <Meter label={t('comp.title')} value={sum.installed} max={sum.total} tone={complete ? 'ok' : 'neutral'} />
        </div>
        <div className="flex items-center gap-2">
          <Button variant="ghost" icon={RefreshCw} busy={checking} disabled={s.running} tip={t('comp.checkTip')} onClick={() => void check()}>
            {t('comp.check')}
          </Button>
          {s.running ? (
            <Button icon={Square} onClick={() => void job.stop()}>
              {t('common.cancel')}
            </Button>
          ) : complete ? (
            <Badge tone="ok" icon={Check}>
              {t(sum.installed === sum.total ? 'comp.all' : 'comp.nothing')}
            </Badge>
          ) : (
            <Button variant="primary" icon={Download} busy={job.busy} onClick={() => install(sum.pending)}>
              {t('comp.installAll', { n: sum.pending.length })}
            </Button>
          )}
        </div>
      </div>

      {restart.length > 0 && !s.running && (
        <div className="mt-4">
          <Note tone="warn" icon={RotateCw}>
            {t('comp.restart', { names: list(restart) })}
          </Note>
        </div>
      )}

      <ul className="mt-3 grid grid-cols-[minmax(0,1fr)_auto] divide-y divide-line-soft">
        {s.items.map((i) => (
          <Item key={i.id} item={i} task={taskOf(s, i.id)} locked={s.running || job.busy || checking} onInstall={() => install([i.id])} onChanged={() => void job.refresh()} />
        ))}
      </ul>
    </div>
  )
}

interface ItemProps {
  item: Component
  task: ComponentTask | undefined
  /** Something is being installed: the other buttons wait. */
  locked: boolean
  onInstall: () => void
  onChanged: () => void
}

function Item({ item: i, task, locked, onInstall, onChanged }: ItemProps) {
  const { t } = useI18n()
  const app = useApp()
  const [log, setLog] = useState(false)
  const failed = task?.step === 'failed'
  const running = task && !ended(task)
  const waiting = task?.step === 'queued'
  const done = task?.step === 'done'
  const state = STATE[done ? 'installed' : stateOf(i)]
  const build = i.builds?.[0]

  const remove = async () => {
    if (!build) return
    const ok = await ask({ title: t('comp.removeTitle'), body: t('comp.removeBody', { name: `llama.cpp ${i.version}`, size: size(build.bytes) }), confirm: t('comp.removeOk') })
    if (!ok) return
    await api('components.remove', { tag: build.tag, backend: build.backend }).catch(fail)
    onChanged()
  }

  return (
    <li className="col-span-full grid grid-cols-subgrid items-center gap-x-1.5 py-3.5">
      <div className="flex min-w-0 items-center gap-4">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-x-2.5 gap-y-1">
            <span className="font-medium">{i.name}</span>
            {i.version && <span className="num text-[13px] text-mute">{i.version}</span>}
            {/* When there is nothing to do, the column on the right already says that it is installed. */}
            {(failed || running || state !== STATE.installed) && (
              <Badge tone={failed ? 'crit' : running ? 'neutral' : state.tone}>
                {t(failed ? 'comp.state.failed' : waiting ? 'comp.step.queued' : running ? 'comp.state.installing' : state.label)}
              </Badge>
            )}
          </div>
          <p className="mt-0.5 text-[13px] text-mute">{t(`comp.what.${i.id}`)}</p>
          {i.latest && !running && <p className="num mt-0.5 text-[13px] text-mute">{t('comp.newest', { version: i.latest })}</p>}
          {i.note && !running && !failed && <p className="mt-0.5 text-[13px] text-ink-2">{i.note}</p>}
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          {!running && !done && (i.pending || i.state === 'outdated') && <span className="num mr-1.5 text-[13px] text-mute">{size(i.bytes, 1)}</span>}
          {build && !running && <IconButton size="md" icon={Trash2} label={t('comp.remove')} disabled={locked} onClick={() => void remove()} />}
          <IconButton size="md" icon={ExternalLink} label={t('comp.page')} onClick={() => void openExternal(i.page)} />
        </div>
      </div>
      {i.state !== 'blocked' && (
        <Action state={done ? 'installed' : i.state} failed={failed} running={!!running && !waiting} locked={locked} asks={i.admin && !app?.elevated} onInstall={onInstall} />
      )}

      {running && !waiting && <Progress task={task} />}
      {failed && (
        <div className="col-span-full mt-2.5">
          <Note
            tone="crit"
            action={
              task.log.length > 0 && (
                <Button size="sm" icon={ChevronDown} aria-expanded={log} onClick={() => setLog(!log)}>
                  {t('comp.log')}
                </Button>
              )
            }
          >
            {task.error}
          </Note>
          {log && (
            <div className="relative mt-2 rounded-lg border border-line bg-track p-3 pr-12">
              <div className="absolute top-1.5 right-1.5">
                <IconButton icon={Copy} label={t('comp.copy')} onClick={() => void copy(task.log.join('\n'), t('comp.copied'))} />
              </div>
              <ol className="flex max-h-48 flex-col gap-1 overflow-y-auto font-mono text-[12px] leading-5 break-all text-mute select-text">
                {task.log.map((line, n) => (
                  <li key={n}>{line}</li>
                ))}
              </ol>
            </div>
          )}
        </div>
      )}
    </li>
  )
}

interface ActionProps {
  state: Component['state']
  failed: boolean
  running: boolean
  locked: boolean
  /** Windows will ask for permission: the button carries its shield, as the ones of Windows do. */
  asks: boolean
  onInstall: () => void
}

function Action({ state, failed, running, locked, asks, onInstall }: ActionProps) {
  const { t } = useI18n()
  if (state === 'restart' && !failed && !running) return null
  if (state === 'installed' && !failed && !running) {
    return (
      <span className="flex h-9 min-w-28 items-center justify-center gap-1.5 text-[13px] text-mute">
        <Check size={15} strokeWidth={2} className="text-ok-2" aria-hidden />
        {t('comp.state.installed')}
      </span>
    )
  }
  return (
    <Button className="min-w-28" busy={running} icon={asks ? ShieldCheck : undefined} tip={asks ? t('comp.admin') : undefined} disabled={locked} onClick={onInstall}>
      {t(failed ? 'comp.retry' : state === 'outdated' ? 'comp.update' : 'comp.install')}
    </Button>
  )
}

export function Progress({ task }: { task: ComponentTask }) {
  const { t } = useI18n()
  const pace = useRef<ReturnType<typeof speed> | null>(null)
  if (task.step === 'downloading') pace.current = pace.current?.done === task.done ? pace.current : speed(pace.current, task.done, performance.now())
  else pace.current = null
  const bytes = task.total !== null && task.step !== 'approval'
  const perSecond = pace.current?.rate ?? 0
  const left = bytes && perSecond > 0 ? ((task.total! - task.done) / perSecond) * 1000 : 0
  return (
    <div className="col-span-full mt-3" role="status">
      <div className={cn('num flex flex-wrap justify-between gap-x-4 text-[13px] text-mute', bytes && 'mb-1.5')}>
        <span>{t(STEP[task.step as keyof typeof STEP])}</span>
        <span>
          {bytes && t('comp.progress', { done: size(task.done), total: size(task.total!) })}
          {left > 1500 && <span className="ml-3">{t('comp.speed', { rate: rate(perSecond), left: duration(left) })}</span>}
        </span>
      </div>
      {bytes && <Meter label={t('comp.state.installing')} value={task.done} max={task.total!} />}
    </div>
  )
}
