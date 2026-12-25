import { Flame, Play, Square } from 'lucide-react'
import { Button, Card, Meter, Note, Page, Segmented, Select, SettingRow, Stat, Toggle } from '@/components/ui'
import { useI18n } from '@/i18n'
import { num, timer } from '@/lib/format'
import { useStore } from '@/lib/store'
import { primaryGpu, useReading } from '@/lib/telemetry'
import type { LoadKind } from '@/types/ipc'
import { EndCard, KINDS, LimitFields, LiveParts, prefs, StressCharts, useStress } from './shared'

/** In seconds. Zero runs until the user stops the test. */
const DURATIONS = [120, 300, 600, 1800, 0]

export default function StressPage() {
  const { t } = useI18n()
  const { data: s, running, busy, begin, stop } = useStress()
  const p = useStore(prefs)
  const cpu = useReading((s) => s.cpu.name)
  const cores = useReading((s) => s.cpu.cores.length) ?? 0
  const gpu = useReading((s) => primaryGpu(s)?.name)
  const set = (patch: Partial<typeof p>) => prefs.set((v) => ({ ...v, ...patch }))
  const ready = p.cpu || p.gpu
  return (
    <Page
      title={t('nav.bench.stress.title')}
      subtitle={t('stress.subtitle')}
      action={
        running ? (
          <Button variant="danger" icon={Square} onClick={() => void stop()}>
            {t('stress.stopNow')}
          </Button>
        ) : (
          <Button variant="primary" icon={Play} busy={busy} disabled={!ready} onClick={() => void begin(p)}>
            {t('common.start')}
          </Button>
        )
      }
    >
      {running && s ? (
        <Card>
          <div className="flex items-center gap-8">
            <Stat size="lg" label={s.starting ? t('stress.preparing') : t('stress.time')} value={timer(s.elapsed)} />
            <div className="min-w-0 flex-1">
              <Meter label={t('common.progress')} value={s.seconds ? s.elapsed : null} max={s.seconds || 1} />
              <p className="num mt-2 text-[13px] text-mute">
                {t(s.blind ? 'stress.blindCutoff' : 'stress.activeCutoff', { left: s.seconds ? t('stress.left', { t: timer(s.seconds - s.elapsed) }) : t('stress.endless') })}
              </p>
            </div>
          </div>
        </Card>
      ) : (
        <Card title={t('stress.what')}>
          <SettingRow title="CPU" hint={cpu !== undefined ? t('stress.cpuLine', { name: cpu, n: num(cores) }) : t('system.cpu')}>
            <Segmented label={t('stress.kind')} value={p.kind} onChange={(kind: LoadKind) => set({ kind })} options={(Object.keys(KINDS) as LoadKind[]).map((k) => ({ value: k, label: t(KINDS[k].label), tip: t(KINDS[k].tip), disabled: !p.cpu }))} />
            <Select
              label={t('stress.threads')}
              disabled={!p.cpu}
              value={p.threads}
              onChange={(threads) => set({ threads })}
              options={[{ value: 0, label: t('stress.allThreads') }, ...[1, 2, 4, 6, 8, 12, 16, 24, 32].filter((n) => n < cores).map((n) => ({ value: n, label: `${n} ${n === 1 ? 'thread' : 'threads'}` }))]}
            />
            <Toggle label={t('stress.testCpu')} checked={p.cpu} onChange={(cpu) => set({ cpu })} />
          </SettingRow>
          <SettingRow title="GPU" hint={gpu ?? t('nav.hw.gpu.title')}>
            <Toggle label={t('stress.testGpu')} checked={p.gpu} onChange={(gpu) => set({ gpu })} />
          </SettingRow>
          <SettingRow title={t('common.duration')} hint={t('stress.durationHint')}>
            <Segmented label={t('common.duration')} options={DURATIONS.map((s) => ({ value: s, label: s ? `${s / 60} min` : t('stress.unlimited') }))} value={p.seconds} onChange={(seconds) => set({ seconds })} />
          </SettingRow>
          <LimitFields disabled={running} />
        </Card>
      )}

      {!running && s?.end && <EndCard end={s.end} s={s} />}
      <LiveParts s={s} running={running} />
      {s && (running || s.end) ? (
        <StressCharts s={s} />
      ) : (
        <Note icon={Flame}>
          {t('stress.warning')}
        </Note>
      )}
    </Page>
  )
}

