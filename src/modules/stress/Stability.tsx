import { Play, Square, Trash2 } from 'lucide-react'
import { useEffect } from 'react'
import { ask, Badge, Button, Card, Empty, Meter, Page, Resolve, Segmented, SettingRow, Stat, Table, Td, Term, Th, Toggle, Tr } from '@/components/ui'
import { useI18n } from '@/i18n'
import { clock, dateTime, num, temp, timer } from '@/lib/format'
import { api, errorText, useApi } from '@/lib/ipc'
import { persisted, useStore } from '@/lib/store'
import { toast } from '@/lib/toast'
import type { StressEntry } from '@/types/ipc'
import { EndCard, LimitFields, LiveParts, OutcomeIcon, prefs, useStress } from './shared'

const MINUTES = [1, 5, 10, 30]
const choice = persisted('stability', { minutes: 5, cpu: true, gpu: true })

export default function StabilityPage() {
  const { t } = useI18n()
  const { data: s, running, busy, begin, stop } = useStress()
  const p = useStore(prefs)
  const c = useStore(choice)
  const history = useApi('stress.history')
  const { refresh } = history
  useEffect(() => {
    if (!running) void refresh()
  }, [running, refresh])

  const clear = async () => {
    if (!(await ask({ title: t('stability.clearTitle'), body: t('stability.clearBody'), confirm: t('common.delete'), danger: true }))) return
    try {
      await api('stress.clearHistory')
      await refresh()
    } catch (e) {
      toast.error(errorText(e))
    }
  }

  return (
    <Page
      title={t('stability.title')}
      subtitle={t('stability.subtitle')}
      action={
        running ? (
          <Button variant="danger" icon={Square} onClick={() => void stop()}>
            {t('common.stop')}
          </Button>
        ) : (
          <Button
            variant="primary"
            icon={Play}
            busy={busy}
            disabled={!c.cpu && !c.gpu}
            onClick={() => void begin({ cpu: c.cpu, gpu: c.gpu, kind: 'mixed', threads: 0, seconds: c.minutes * 60, cpuLimit: p.cpuLimit, gpuLimit: p.gpuLimit })}
          >
            {t('stability.checkFor', { n: num(c.minutes) })}
          </Button>
        )
      }
    >
      {running && s ? (
        <Card>
          <div className="grid items-center gap-x-8 gap-y-4 xl:grid-cols-[auto_1fr_auto_auto_auto]">
            <Stat size="lg" label={s.starting ? t('common.preparing') : t('stability.remaining')} value={s.seconds ? timer(s.seconds - s.elapsed) : timer(s.elapsed)} />
            <Meter label={t('common.progress')} value={s.seconds ? s.elapsed : null} max={s.seconds || 1} />
            <Stat label={t('stability.cpuMath')} value={s.cpu ? num(s.cpu.checks) : '—'} hint={s.cpu ? (s.cpu.errors ? t('stability.wrong', { n: num(s.cpu.errors) }) : t('stability.allRight')) : t('stability.outside')} tone={s.cpu?.errors ? 'crit' : 'neutral'} />
            <Stat label={t('stability.gpuMath')} value={s.gpu ? num(s.gpu.checks) : '—'} hint={s.gpu ? (s.gpu.artifacts ? t('stability.wrong', { n: num(s.gpu.artifacts) }) : t('stability.allRight')) : t('stability.outside')} tone={s.gpu?.artifacts ? 'crit' : 'neutral'} />
            <Stat label={<Term k="WHEA">{t('stability.hwErrors')}</Term>} value={num(s.events.length)} hint={t('stability.byWindows')} tone={s.events.length ? 'crit' : 'neutral'} />
          </div>
        </Card>
      ) : (
        <Card title={t('stability.how')}>
          <SettingRow title={t('common.duration')} hint={t('stability.durationHint')}>
            <Segmented label={t('common.duration')} options={MINUTES.map((m) => ({ value: m, label: `${m} min` }))} value={c.minutes} onChange={(minutes) => choice.set((v) => ({ ...v, minutes }))} />
          </SettingRow>
          <SettingRow title={t('stability.cpuRam')} hint={t('stability.cpuRamHint')}>
            <Toggle label={t('stability.checkCpu')} checked={c.cpu} onChange={(cpu) => choice.set((v) => ({ ...v, cpu }))} />
          </SettingRow>
          <SettingRow title="GPU" hint={t('stability.gpuHint')}>
            <Toggle label={t('stability.checkGpu')} checked={c.gpu} onChange={(gpu) => choice.set((v) => ({ ...v, gpu }))} />
          </SettingRow>
          <LimitFields disabled={running} />
        </Card>
      )}
      {!running && s?.end && <EndCard end={s.end} s={s} />}
      {running && <LiveParts s={s} running />}
      <Card
        title={t('stability.log')}
        action={
          history.data?.length ? (
            <Button size="sm" variant="ghost" icon={Trash2} onClick={() => void clear()}>
              {t('common.delete')}
            </Button>
          ) : null
        }
      >
        <Resolve q={history}>{(h) => <Log entries={h} />}</Resolve>
      </Card>
    </Page>
  )
}

function Log({ entries }: { entries: StressEntry[] }) {
  const { t } = useI18n()
  if (!entries.length) return <Empty title={t('stability.none')}>{t('stability.noneHint')}</Empty>
  return (
    <Table className="max-h-[440px]">
      <thead>
        <tr>
          <Th>{t('common.result')}</Th>
          <Th>{t('common.when')}</Th>
          <Th>{t('stability.tested')}</Th>
          <Th right>{t('common.duration')}</Th>
          <Th right>{t('stability.cpuMax')}</Th>
          <Th right>{t('stability.gpuMax')}</Th>
          <Th right>{t('stability.cpuMinClock')}</Th>
        </tr>
      </thead>
      <tbody>
        {entries.map((e) => (
          <Tr key={e.ts}>
            <Td>
              <span className="flex items-center gap-2.5" data-tip={e.end.text}>
                <OutcomeIcon outcome={e.end.outcome} size={16} />
                {e.end.title}
              </span>
            </Td>
            <Td className="num whitespace-nowrap text-mute">{dateTime(e.ts)}</Td>
            <Td>
              <span className="flex gap-1.5">
                {e.cpu && <Badge>CPU</Badge>}
                {e.gpu && <Badge>GPU</Badge>}
              </span>
            </Td>
            <Td right>
              {timer(e.elapsed)}
              {e.planned > 0 && <span className="text-mute"> / {timer(e.planned)}</span>}
            </Td>
            <Td right>{e.peak.cpuTemp === null ? '—' : temp(e.peak.cpuTemp)}</Td>
            <Td right>{e.peak.gpuTemp === null ? '—' : temp(e.peak.gpuTemp)}</Td>
            <Td right>{e.peak.cpuMhzMin === null ? '—' : clock(e.peak.cpuMhzMin)}</Td>
          </Tr>
        ))}
      </tbody>
    </Table>
  )
}
