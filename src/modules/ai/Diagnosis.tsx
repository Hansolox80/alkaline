import { RefreshCw, Send } from 'lucide-react'
import { useEffect, useState } from 'react'
import { Button, Card, Checkbox, ErrorNote, Loading, Note, TextArea, TextInput } from '@/components/ui'
import { useI18n } from '@/i18n'
import { num } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { persisted, useStore } from '@/lib/store'
import type { Target } from './runtimes'
import { Field } from './shared'
import { fresh, send, target, useTalking } from './talk'
import { nameOf, TargetSelect, useFirst, useTargets } from './targets'

const PARTS = ['health', 'crashes', 'temps', 'bottleneck'] as const
const parts = persisted('aiDiagnosis', { health: true, crashes: true, temps: true, bottleneck: true })

/** A report of this PC, without anything personal, for a model of this PC to explain. */
export function DiagnosisView({ onSent }: { onSent: () => void }) {
  const { t } = useI18n()
  const p = useStore(parts)
  const to = useStore(target)
  const busy = useTalking()
  const all = useTargets()
  useFirst(all, to, target.set)
  const q = useApi('ai.diagnosis', p)
  const [text, setText] = useState<string | null>(null)
  const [question, setQuestion] = useState('')
  const written = q.data?.text
  // Another report replaces what was on the screen.
  useEffect(() => setText(null), [written])
  const shown = text ?? written ?? ''
  const size = useTokens(shown, to)
  const go = () => {
    if (!to || !q.data) return
    fresh(q.data.system)
    void send([shown.trim(), question.trim()].filter(Boolean).join('\n\n'), to, nameOf(all, to))
    onSent()
  }
  return (
    <Card title={t('ai.diag.title')} info={t('ai.diag.about')}>
      <div className="grid gap-7 lg:grid-cols-[minmax(0,1fr)_290px]">
        <div className="flex min-w-0 flex-col">
          <div className="mb-1.5 flex items-center justify-between gap-4 text-[13px] text-mute">
            <span>{t('ai.diag.preview')}</span>
            {size !== null && <span className="num">{t('ai.diag.tokens', { n: num(size) })}</span>}
          </div>
          {q.error && !q.data ? (
            <ErrorNote error={q.error} onRetry={() => void q.refresh()} />
          ) : q.data ? (
            <TextArea aria-label={t('ai.diag.preview')} className="h-[430px] font-mono text-[12.5px]" value={shown} onChange={(e) => setText(e.target.value)} />
          ) : (
            <Loading />
          )}
        </div>
        <div className="flex flex-col gap-4">
          <Field label={t('ai.diag.include')}>
            <div className="flex flex-col gap-2.5">
              {PARTS.map((id) => (
                <label key={id} className="flex items-center gap-2.5 text-[13.5px]">
                  <Checkbox label={t(`ai.diag.${id}`)} checked={p[id]} onChange={(on) => parts.set((x) => ({ ...x, [id]: on }))} />
                  {t(`ai.diag.${id}`)}
                </label>
              ))}
            </div>
          </Field>
          <Button size="sm" icon={RefreshCw} className="self-start" busy={q.loading} onClick={() => (setText(null), void q.refresh())}>
            {t('ai.diag.rebuild')}
          </Button>
          <Field label={t('ai.diag.question')}>
            <TextInput aria-label={t('ai.diag.question')} className="w-full" maxLength={500} placeholder={t('ai.diag.questionHint')} value={question} onChange={(e) => setQuestion(e.target.value)} />
          </Field>
          <Field label={t('ai.to.label')}>
            <TargetSelect all={all} label={t('ai.to.label')} value={to} onChange={target.set} className="w-full" />
          </Field>
          <Button variant="primary" icon={Send} disabled={!to || busy || !shown.trim()} onClick={go}>
            {t('ai.diag.send')}
          </Button>
          <Note>{t('ai.diag.small')}</Note>
        </div>
      </div>
    </Card>
  )
}

/** Counts while the person writes, without asking at every letter. */
function useTokens(text: string, who: Target | null): number | null {
  const [n, setN] = useState<number | null>(null)
  const to = who && 'runtime' in who ? who : null
  useEffect(() => {
    if (!text) return setN(null)
    let alive = true
    const timer = setTimeout(() => {
      api('ai.tokens', { text, ...(to && { to }) }).then(
        (r) => alive && setN(r.tokens),
        () => alive && setN(null),
      )
    }, 400)
    return () => {
      alive = false
      clearTimeout(timer)
    }
  }, [text, to])
  return n
}
