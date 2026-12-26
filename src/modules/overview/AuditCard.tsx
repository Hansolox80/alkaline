import { RefreshCw } from 'lucide-react'
import { useCallback, useEffect, useState } from 'react'
import { Badge, Button, Card, Empty, ErrorNote, IconButton, Loading, Modal, SeverityIcon, cn } from '@/components/ui'
import { useI18n } from '@/i18n'
import { useApp, useConfig } from '@/lib/app'
import { ago } from '@/lib/format'
import { intentStore } from '@/lib/nav'
import { useStore } from '@/lib/store'
import type { Finding } from '@/types/ipc'
import { applyWithGuard, auditStore, bySeverity, isIssue, isUnknown, runAudit, scoreLabel } from './audit'

const tone = (n: number) => (n >= 75 ? 'ok' : n >= 50 ? 'warn' : 'crit')
/** The least height of a row with its two lines, in pixels. The rows share what is left over. */
const ROW = 44

export function AuditCard({ className }: { className?: string }) {
  const { t } = useI18n()
  const { data, busy, error } = useStore(auditStore)
  const [open, setOpen] = useState<string | null>(null)
  const [all, setAll] = useState(false)
  const auto = useConfig()?.auditOnOpen

  useEffect(() => {
    const asked = intentStore.get() === 'audit'
    if (asked) intentStore.set(null)
    if (asked || auto) void runAudit(asked)
  }, [auto])

  useEffect(() => {
    // Anyone coming back after changing something in Windows finds a fresh check, not the old one.
    const back = () => {
      const last = auditStore.get().data?.ts
      if (last && Date.now() - last > 5 * 60_000) void runAudit(true)
    }
    window.addEventListener('focus', back)
    return () => window.removeEventListener('focus', back)
  }, [])

  const list = data ? bySeverity(data.findings) : []
  const issues = list.filter(isIssue).length
  const unknown = list.filter(isUnknown).length
  // Open issues first; the space left over confirms what is fine.
  const [box, rows] = useRows(ROW)
  const rest = Math.max(0, list.length - rows)
  const shown = all ? list : list.slice(0, rows)

  return (
    <Card
      title={t('audit.title')}
      className={cn('@container', className)}
      action={
        data && (
          <>
            <Badge
              tone={data.partial ? 'neutral' : tone(data.score)}
              tip={[t('audit.scoreTip', { score: data.score }), unknown > 0 && t('audit.notChecked', { n: unknown })].filter(Boolean).join(' ')}
            >
              {data.partial ? (
                t('audit.partial')
              ) : (
                <span className="num">
                  {data.score}
                  <span className="@max-[360px]:hidden"> · {scoreLabel(data.score)}</span>
                </span>
              )}
            </Badge>
            <IconButton
              icon={RefreshCw}
              label={t('audit.again', { when: ago(data.ts) })}
              className={cn(busy && '[&>svg]:animate-spin')}
              disabled={busy}
              onClick={() => void runAudit(true)}
            />
          </>
        )
      }
    >
      {!data && <Before error={error} idle={!busy && auto === false} />}
      {data && (
        <>
          {/* The card has the height of its neighbor: the list shows what fits and, when opened, scrolls inside. Its bar stays
              over the margin of the card, and the texts where they were. */}
          <ul ref={box} className={cn('-ml-2 flex min-h-0 flex-[1_1_0] flex-col', all ? '-mr-[18px] overflow-y-auto [scrollbar-gutter:stable]' : '-mr-2 overflow-hidden')}>
            {shown.map((f) => (
              <li key={f.id} className="flex max-h-[52px] min-h-11 flex-1">
                <button
                  type="button"
                  onClick={() => setOpen(f.id)}
                  className="flex min-w-0 flex-1 items-center gap-3 rounded-lg px-2 text-left -outline-offset-2 hover:bg-pill-hover"
                >
                  <SeverityIcon severity={f.severity} />
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-[14px] leading-5">{f.title}</span>
                    <span className="num block truncate text-[12.5px] leading-[18px] text-mute">{f.summary}</span>
                  </span>
                </button>
              </li>
            ))}
          </ul>
          {rest > 0 && (
            <Button variant="ghost" size="sm" className="flush-left mt-1 self-start" aria-expanded={all} onClick={() => setAll(!all)}>
              {all ? t('audit.less') : issues > rows ? t('audit.moreIssues', { n: issues - rows }) : t('audit.moreItems', { n: rest })}
            </Button>
          )}
        </>
      )}
      {open !== null && data && <AuditDialog findings={list} focus={open} score={data.partial ? null : data.score} onClose={() => setOpen(null)} />}
    </Card>
  )
}

/** How many rows of this height fit in the element, which is measured again when it changes size. */
function useRows(row: number): [(el: HTMLElement | null) => (() => void) | undefined, number] {
  const [rows, setRows] = useState(3)
  const ref = useCallback(
    (el: HTMLElement | null) => {
      if (!el) return undefined
      const watch = new ResizeObserver(([e]) => e && setRows(Math.max(1, Math.floor(e.contentRect.height / row))))
      watch.observe(el)
      return () => watch.disconnect()
    },
    [row],
  )
  return [ref, rows]
}

/** The card before the first result. */
function Before({ error, idle }: { error: unknown; idle: boolean }) {
  const { t } = useI18n()
  if (error) return <ErrorNote error={error} onRetry={() => void runAudit(true)} />
  if (!idle) return <Loading text={t('audit.checking')} />
  return (
    <Empty title={t('audit.idle')} action={<Button onClick={() => void runAudit(true)}>{t('audit.run')}</Button>}>
      {t('audit.idleHint')}
    </Empty>
  )
}

function AuditDialog({ findings, focus, score, onClose }: { findings: Finding[]; focus: string; score: number | null; onClose: () => void }) {
  const { t } = useI18n()
  const [sel, setSel] = useState(focus)
  const issues = findings.filter(isIssue)
  const unknown = findings.filter(isUnknown)
  const good = findings.filter((f) => !isIssue(f) && !isUnknown(f))
  return (
    <Modal title={score === null ? t('audit.title') : t('audit.dialogTitle', { score })} onClose={onClose} width={640} footer={<Button onClick={onClose}>{t('common.close')}</Button>}>
      {issues.length > 0 && <Group title={t('audit.toImprove', { n: issues.length })} list={issues} sel={sel} onSel={setSel} onClose={onClose} />}
      {unknown.length > 0 && <Group title={t('audit.unknown')} list={unknown} sel={sel} onSel={setSel} onClose={onClose} />}
      {good.length > 0 && <Group title={t('audit.allGood')} list={good} sel={sel} onSel={setSel} onClose={onClose} />}
    </Modal>
  )
}

function Group({ title, list, sel, onSel, onClose }: { title: string; list: Finding[]; sel: string; onSel: (id: string) => void; onClose: () => void }) {
  return (
    <section className="mb-4 last:mb-0">
      <h3 className="mb-1 text-[12.5px] text-mute">{title}</h3>
      <div className="flex flex-col gap-1.5">
        {list.map((f) => (
          <Item key={f.id} f={f} open={sel === f.id} onToggle={() => onSel(sel === f.id ? '' : f.id)} onClose={onClose} />
        ))}
      </div>
    </section>
  )
}

function Item({ f, open, onToggle, onClose }: { f: Finding; open: boolean; onToggle: () => void; onClose: () => void }) {
  const { t } = useI18n()
  const elevated = useApp()?.elevated ?? false
  const [busy, setBusy] = useState(false)
  const act = async () => {
    if (!f.action) return
    if (f.action.kind !== 'fix' || f.action.target.startsWith('display:')) onClose()
    setBusy(true)
    await applyWithGuard(f, elevated)
    setBusy(false)
  }
  const locked = f.action?.kind === 'fix' && f.action.needsAdmin && !elevated
  return (
    <div className={cn('rounded-lg border border-line text-ink', open && 'bg-pill-hover/60')}>
      <button type="button" aria-expanded={open} onClick={onToggle} className="flex w-full items-center gap-3 px-3 py-2.5 text-left">
        <SeverityIcon severity={f.severity} />
        <span className="min-w-0 flex-1">
          <span className="block font-medium">{f.title}</span>
          <span className="num block text-[12.5px] text-mute">{f.summary}</span>
        </span>
        {f.action && !open && isIssue(f) && <span className="shrink-0 text-[12.5px] text-mute">{f.action.label}</span>}
      </button>
      {open && (f.impact || f.action) && (
        <div className="px-3 pb-3 pl-10">
          {f.impact && <p className="selectable text-[13px] text-mute">{f.impact}</p>}
          {f.action && (
            <div className="mt-3 flex items-center gap-3">
              <Button size="sm" variant={isIssue(f) ? 'primary' : 'secondary'} busy={busy} onClick={() => void act()}>
                {locked ? t('common.restartAsAdmin') : f.action.label}
              </Button>
              {locked && <span className="text-[12.5px] text-mute">{t('common.needsFullMode')}</span>}
              {f.action.needsReboot && !locked && <span className="text-[12.5px] text-mute">{t('common.afterReboot')}</span>}
            </div>
          )}
        </div>
      )}
    </div>
  )
}
