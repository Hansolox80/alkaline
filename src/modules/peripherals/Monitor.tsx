import { AppWindow, Blend, Contrast, Grid3x3, Settings2, Sun, type LucideIcon } from 'lucide-react'
import { useState } from 'react'
import { Badge, Button, Card, KV, Note, Page, Resolve, type BadgeTone } from '@/components/ui'
import { useI18n, type PlainKey } from '@/i18n'
import { openExternal } from '@/lib/app'
import { api, errorText, useApi } from '@/lib/ipc'
import { openLab } from '@/lib/lab'
import { canGoFaster, refreshRate } from '@/lib/monitor'
import { toast } from '@/lib/toast'
import type { Monitor } from '@/types/ipc'

const TESTS: { icon: LucideIcon; title: PlainKey; text: PlainKey }[] = [
  { icon: Grid3x3, title: 'monitor.pixels', text: 'monitor.pixelsText' },
  { icon: Sun, title: 'monitor.uniformity', text: 'monitor.uniformityText' },
  { icon: Blend, title: 'monitor.gradient', text: 'monitor.gradientText' },
  { icon: Contrast, title: 'monitor.contrast', text: 'monitor.contrastText' },
  { icon: AppWindow, title: 'monitor.motion', text: 'monitor.motionText' },
]

const HDR: Record<NonNullable<Monitor['hdr']>, { label: PlainKey; tone: BadgeTone }> = {
  on: { label: 'monitor.hdrOn', tone: 'ok' },
  off: { label: 'monitor.hdrOff', tone: 'neutral' },
  unsupported: { label: 'monitor.noHdr', tone: 'neutral' },
}

export default function MonitorPage() {
  const { t } = useI18n()
  const q = useApi('peripherals.monitors')
  return (
    <Page
      title={t('nav.net.monitor.title')}
      subtitle={t('monitor.subtitle')}
      action={
        <Button icon={Settings2} onClick={() => void openExternal('ms-settings:display')}>
          {t('monitor.windows')}
        </Button>
      }
    >
      <Resolve q={q}>
        {(list) =>
          list.map((m) => <Item key={m.device} m={m} onChange={q.refresh} />)
        }
      </Resolve>
      <Card title={t('monitor.what')} subtitle={t('monitor.whatHint')}>
        <ul className="grid gap-x-8 gap-y-4 sm:grid-cols-2 xl:grid-cols-5">
          {TESTS.map(({ icon: Icon, title, text }) => (
            <li key={title}>
              <Icon size={18} strokeWidth={1.6} className="mb-2 text-mute" aria-hidden />
              <div className="font-medium">{t(title)}</div>
              <p className="text-[13px] text-mute">{t(text)}</p>
            </li>
          ))}
        </ul>
        <p className="mt-5 text-[13px] text-mute">{t('monitor.keys')}</p>
      </Card>
    </Page>
  )
}

function Item({ m, onChange }: { m: Monitor; onChange: () => Promise<void> }) {
  const { t } = useI18n()
  const [busy, setBusy] = useState(false)
  const slow = canGoFaster(m)
  const native = m.native && (m.native[0] !== m.current.width || m.native[1] !== m.current.height)
  const fix = async () => {
    setBusy(true)
    try {
      await api('overview.fix', { target: `display:${m.device}` })
      toast.ok(t('monitor.fixed', { name: m.name, hz: m.maxHz }))
      await onChange()
    } catch (e) {
      toast.error(errorText(e))
    } finally {
      setBusy(false)
    }
  }
  return (
    <Card
      eyebrow={m.adapter}
      title={m.name}
      action={
        <>
          {m.primary && <Badge>{t('monitor.primary')}</Badge>}
          {m.hdr && <Badge tone={HDR[m.hdr].tone}>{t(HDR[m.hdr].label)}</Badge>}
          <Button variant="primary" onClick={() => void openLab({ view: 'monitor', device: m.device })}>
            {t('monitor.test')}
          </Button>
        </>
      }
    >
      {slow && (
        <div className="mb-4">
          <Note
            tone="warn"
            action={
              <Button size="sm" busy={busy} onClick={() => void fix()}>
                {t('monitor.use', { hz: m.maxHz })}
              </Button>
            }
          >
            {t('monitor.canDoMore', { hz: m.current.hz, max: m.maxHz })}
          </Note>
        </div>
      )}
      <KV
        cols={2}
        rows={[
          [t('system.resolution'), `${m.current.width} × ${m.current.height}${native ? t('monitor.belowNative') : ''}`],
          [t('monitor.rate'), refreshRate(m)],
          [t('monitor.native'), m.native ? `${m.native[0]} × ${m.native[1]}` : t('monitor.resUnknown')],
          [t('monitor.rates'), m.rates.length ? `${m.rates.join(', ')} Hz` : t('monitor.ratesUnknown')],
        ]}
      />
    </Card>
  )
}
