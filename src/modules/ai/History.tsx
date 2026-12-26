import { Trash2, X } from 'lucide-react'
import { useState } from 'react'
import { ask, Button, Card, Checkbox, DeltaText, IconButton, Note, Table, Td, Th, Tr } from '@/components/ui'
import { useI18n } from '@/i18n'
import { useConfig } from '@/lib/app'
import { delta } from '@/lib/compare'
import { fail } from '@/lib/fail'
import { ago, dateTime, facts, list } from '@/lib/format'
import { api } from '@/lib/ipc'
import type { AiRun } from '@/types/ai'
import { measureText } from './BenchViews'
import { kilo, tokens } from './format'
import { bound, changed, compare, engineOf, main, options, type MeasureId } from './runs'

/** Everything measured on this PC. Two results of the same test can be put side by side. */
export function History({ runs, shown, onShow, refresh }: { runs: AiRun[]; shown: string | null; onShow: (r: AiRun) => void; refresh: () => Promise<void> }) {
  const { t } = useI18n()
  const [marked, setMarked] = useState<string[]>([])
  const pair = marked.flatMap((id) => runs.find((r) => r.id === id) ?? [])
  const kind = pair[0]?.kind
  const mark = (r: AiRun, on: boolean) => setMarked((m) => (on ? [...m.filter((id) => runs.some((x) => x.id === id && x.kind === r.kind)), r.id].slice(-2) : m.filter((id) => id !== r.id)))
  const remove = async (r: AiRun) => {
    const ok = await ask({ title: t('ai.hist.deleteTitle'), body: t('ai.hist.deleteBody', { model: r.model, when: dateTime(r.ts) }), confirm: t('common.delete'), danger: true })
    if (!ok) return
    await api('ai.deleteRun', { id: r.id }).catch(fail)
    setMarked((m) => m.filter((id) => id !== r.id))
    await refresh()
  }
  return (
    <Card
      title={t('ai.hist.title')}
      info={t('ai.hist.about')}
      action={
        marked.length > 0 && (
          <Button size="sm" icon={X} onClick={() => setMarked([])}>
            {t('ai.hist.clear')}
          </Button>
        )
      }
    >
      <Table className="max-h-[340px]">
        <thead>
          <tr>
            <Th />
            <Th>{t('ai.hist.when')}</Th>
            <Th>{t('ai.hist.test')}</Th>
            <Th>{t('ai.calc.model')}</Th>
            <Th right>{t('ai.hist.result')}</Th>
            <Th />
          </tr>
        </thead>
        <tbody>
          {[...runs].reverse().map((r) => {
            const v = main(r)
            const last = r.curve.at(-1)
            return (
              <Tr key={r.id} selected={r.id === shown} onClick={() => onShow(r)} className="cursor-pointer">
                <Td onClick={(e) => e.stopPropagation()}>
                  <Checkbox label={t('ai.hist.mark', { model: r.model, when: ago(r.ts) })} checked={marked.includes(r.id)} disabled={kind !== undefined && kind !== r.kind} onChange={(on) => mark(r, on)} />
                </Td>
                <Td className="whitespace-nowrap text-mute" data-tip={dateTime(r.ts)}>
                  {ago(r.ts)}
                </Td>
                <Td className="whitespace-nowrap">{t(`ai.bench.${r.kind}`)}</Td>
                <Td className="w-full max-w-0">
                  <button type="button" className="block w-full truncate text-left font-medium" data-tip={r.model} onClick={() => onShow(r)}>
                    {r.model}
                  </button>
                  <span className="block truncate text-[12.5px] text-mute">{facts([engineOf(t, r), ...options(t, r)])}</span>
                </Td>
                <Td right>
                  {v === null ? '—' : tokens(v)}
                  {last && <span className="ml-1.5 text-mute">({kilo(last.context)})</span>}
                </Td>
                <Td onClick={(e) => e.stopPropagation()}>
                  <IconButton icon={Trash2} label={t('common.delete')} onClick={() => void remove(r)} />
                </Td>
              </Tr>
            )
          })}
        </tbody>
      </Table>
      {pair.length === 1 && <p className="mt-3 text-[13px] text-mute">{t('ai.hist.oneMore')}</p>}
      {pair.length === 2 && <Pair a={pair[0]!} b={pair[1]!} />}
    </Card>
  )
}

function Pair({ a: one, b: two }: { a: AiRun; b: AiRun }) {
  const { t } = useI18n()
  const price = useConfig()?.kwhPrice ?? 0
  // The oldest one comes first, so that the difference tells what changed since then.
  const [a, b] = one.ts <= two.ts ? [one, two] : [two, one]
  const what = changed(a, b)
  const value = (r: AiRun, id: MeasureId, v: number) => {
    const limit = r.energy && (id === 'perWatt' ? bound(r.energy.missing, '≤') : id === 'kwhMillion' && bound(r.energy.missing, '≥'))
    return `${limit || ''}${measureText(t, id, v, price)}`
  }
  const head = (r: AiRun) => (
    <>
      <div className="font-medium text-ink">{engineOf(t, r)}</div>
      <div className="max-w-64 truncate font-normal" data-tip={r.model}>
        {r.model}
      </div>
    </>
  )
  return (
    <div className="mt-5 border-t border-line-soft pt-4">
      <div className="mb-3">
        <Note>{what.length ? t('ai.hist.changed', { list: list(what.map((c) => t(`ai.change.${c}`))) }) : t('ai.hist.same')}</Note>
      </div>
      <Table>
        <thead>
          <tr>
            <Th>{t('ai.hist.measure')}</Th>
            <Th right>{head(a)}</Th>
            <Th right>{head(b)}</Th>
            <Th right>{t('ai.hist.diff')}</Th>
          </tr>
        </thead>
        <tbody>
          {compare(a, b).map((r) => {
            const name = t(`ai.m.${r.id}`)
            return (
              <Tr key={`${r.id}${r.context}`}>
                <Td>{r.context === null ? name : t('ai.m.at', { name, n: kilo(r.context) })}</Td>
                <Td right>{value(a, r.id, r.a)}</Td>
                <Td right>{value(b, r.id, r.b)}</Td>
                <Td right>
                  <DeltaText value={delta(r.b, r.a, r.lower)} />
                </Td>
              </Tr>
            )
          })}
        </tbody>
      </Table>
    </div>
  )
}
