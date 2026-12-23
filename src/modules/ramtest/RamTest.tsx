import { Check, Info, Play, Square } from 'lucide-react'
import { Button, Card, cn, Meter, Note, Page, Segmented, SettingRow, Slider, Stat, Table, Td, Term, Th, Tr } from '@/components/ui'
import { useI18n } from '@/i18n'
import { mem, num, rate, size, time, timer } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import { useJob } from '@/lib/job'
import { persisted, useStore } from '@/lib/store'
import type { RamStatus } from '@/types/ipc'
import { OutcomeIcon } from '../stress/shared'

const prefs = persisted('ramtest', { percent: 80, passes: 2 })
/** Zero repeats until the user stops the test. */
const PASSES = [1, 2, 4, 10, 0]

export default function RamTestPage() {
  const { t, rich } = useI18n()
  const job = useJob('ramtest.status', 'ramtest.start', 'ramtest.stop', 500)
  const s = job.data
  const p = useStore(prefs)
  const room = useApi('ramtest.room', undefined, { every: 3000, enabled: !job.running })
  const bytes = room.data ? Math.min((room.data.free * p.percent) / 100, room.data.usable) : null
  return (
    <Page
      title={t('nav.bench.ram.title')}
      subtitle={rich('ramtest.subtitle', { whea: <Term k="WHEA" /> })}
      action={
        job.running ? (
          <Button variant="danger" icon={Square} onClick={() => void job.stop()}>
            {t('common.stop')}
          </Button>
        ) : (
          <Button variant="primary" icon={Play} busy={job.busy} onClick={() => void job.start(p)}>
            {bytes === null ? t('ramtest.test') : t('ramtest.testSize', { size: mem(bytes) })}
          </Button>
        )
      }
    >
      {job.running && s ? (
        <Live s={s} />
      ) : (
        <Card title={t('ramtest.howMuch')}>
          <SettingRow title={t('ramtest.used')} hint={room.data ? t('ramtest.free', { free: mem(room.data.free), total: mem(room.data.total) }) : t('ramtest.reading')}>
            <Slider label={t('ramtest.percent')} min={10} max={95} step={5} value={p.percent} onChange={(percent) => prefs.set((v) => ({ ...v, percent }))} className="w-52" />
            <span className="num min-w-28 text-right whitespace-nowrap">
              {num(p.percent)}% <span className="text-mute">{bytes === null ? '' : `(${mem(bytes)})`}</span>
            </span>
          </SettingRow>
          <SettingRow title={t('ramtest.repeats')} hint={t('ramtest.repeatsHint')}>
            <Segmented label={t('ramtest.repeats')} options={PASSES.map((n) => ({ value: n, label: n === 1 ? t('ramtest.once') : n ? num(n) : t('ramtest.endless') }))} value={p.passes} onChange={(passes) => prefs.set((v) => ({ ...v, passes }))} />
          </SettingRow>
        </Card>
      )}
      {!job.running && s?.end && <Result s={s} />}
      {s && s.faults.length > 0 && <Faults s={s} />}
      <Note icon={Info}>
        {t('ramtest.note')}
      </Note>
    </Page>
  )
}

function Live({ s }: { s: RamStatus }) {
  const { t } = useI18n()
  return (
    <Card>
      <div className="grid grid-cols-2 gap-6 xl:grid-cols-5">
        <Stat size="lg" label={s.starting ? t('ramtest.reserving') : t('ramtest.time')} value={timer(s.elapsed)} />
        <Stat label={t('ramtest.inTest')} value={s.bytes ? mem(s.bytes) : '—'} hint={s.bytes ? (s.locked ? t('ramtest.locked') : t('ramtest.pageable')) : undefined} />
        <Stat label={t('common.speed')} value={s.rate ? rate(s.rate) : '—'} hint={s.threads ? `${num(s.threads)} threads` : undefined} />
        <Stat label={t('ramtest.errors')} value={num(s.errors)} tone={s.errors ? 'crit' : 'neutral'} hint={t('ramtest.processed', { size: size(s.processed) })} />
        <Stat label={t('ramtest.whea')} value={num(s.events.length)} tone={s.events.length ? 'crit' : 'neutral'} hint={s.events[0]?.text ?? t('ramtest.noneLogged')} />
      </div>
      <div className="mt-6">
        <div className="num mb-2 flex justify-between text-[13px] text-mute">
          <span>{s.passes ? t('ramtest.passOf', { n: num(Math.max(1, s.pass)), total: num(s.passes) }) : t('ramtest.pass', { n: num(Math.max(1, s.pass)) })}</span>
          <span>{num(s.progress * 100)}%</span>
        </div>
        <Meter label={t('ramtest.passProgress')} value={s.progress} max={1} />
      </div>
      <ol className="mt-5 grid grid-cols-2 gap-x-8 gap-y-2 text-[13px] md:grid-cols-3">
        {s.tests.map((name, i) => (
          <li key={name} className={cn('flex items-center gap-2', i === s.test ? 'font-medium' : 'text-mute')}>
            <span className="flex size-4 items-center justify-center">{i < s.test ? <Check size={14} className="text-ok-2" aria-label={t('common.done')} /> : <span className={cn('size-1.5 rounded-full', i === s.test ? 'bg-ink' : 'bg-line-strong')} />}</span>
            {name}
          </li>
        ))}
      </ol>
    </Card>
  )
}

function Result({ s }: { s: RamStatus }) {
  return (
    <Card>
      <div className="flex items-start gap-3.5" role="status">
        <OutcomeIcon outcome={s.end!.outcome} size={24} />
        <div>
          <div className="text-[16px] font-semibold">{s.end!.title}</div>
          <p className="mt-0.5 text-[13.5px] text-mute">{s.end!.text}</p>
        </div>
      </div>
    </Card>
  )
}

function Faults({ s }: { s: RamStatus }) {
  const { t } = useI18n()
  return (
    <Card title={t('ramtest.found')} subtitle={s.errors > s.faults.length ? t('ramtest.first', { n: num(s.faults.length), total: num(s.errors) }) : undefined}>
      <Table className="max-h-[360px]">
        <thead>
          <tr>
            <Th>{t('common.time')}</Th>
            <Th>{t('ramtest.pattern')}</Th>
            <Th right>{t('ramtest.position')}</Th>
            <Th>{t('ramtest.written')}</Th>
            <Th>{t('ramtest.read')}</Th>
            <Th right>{t('ramtest.flipped')}</Th>
          </tr>
        </thead>
        <tbody>
          {s.faults.map((f, i) => (
            <Tr key={i}>
              <Td className="num text-mute">{time(f.ts)}</Td>
              <Td>{f.test}</Td>
              <Td right>{size(f.offset)}</Td>
              <Td className="selectable font-mono text-[12.5px]">{f.expected}</Td>
              <Td className="selectable font-mono text-[12.5px]">{f.found}</Td>
              <Td right>{num(f.bits)}</Td>
            </Tr>
          ))}
        </tbody>
      </Table>
    </Card>
  )
}
