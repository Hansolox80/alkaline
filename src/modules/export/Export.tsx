import { Braces, FileText, Image as ImageIcon } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { Button, Card, ErrorNote, Loading, Note, Page, SettingRow, Toggle } from '@/components/ui'
import { useI18n } from '@/i18n'
import { stamp } from '@/lib/format'
import { api, errorText, useApi } from '@/lib/ipc'
import { toast } from '@/lib/toast'
import { drawCard } from './card'
import { toHtml } from './html'

type Ext = 'html' | 'json' | 'png'

export default function Export() {
  const { t } = useI18n()
  const [anonymize, setAnonymize] = useState(false)
  const [busy, setBusy] = useState<Ext | null>(null)
  const q = useApi('export.report', { anonymize })
  const canvas = useRef<HTMLCanvasElement>(null)
  const report = q.data?.anonymized === anonymize ? q.data : undefined

  useEffect(() => {
    if (report && canvas.current) void drawCard(canvas.current, report)
  }, [report, t])

  const save = async (ext: Ext) => {
    setBusy(ext)
    try {
      // Asks again so that the file carries the readings of this moment.
      const r = await api('export.report', { anonymize })
      let data: string
      if (ext === 'html') data = toHtml(r)
      else if (ext === 'json') data = JSON.stringify(r, null, 2)
      else {
        const c = document.createElement('canvas')
        await drawCard(c, r)
        data = c.toDataURL('image/png').split(',')[1]!
      }
      const { path } = await api('export.save', { ext, name: `alkaline_${stamp(r.generatedMs)}${anonymize ? '_anonymous' : ''}`, data })
      if (path) toast.ok(t('export.saved'), { label: t('export.showFolder'), run: () => void api('app.reveal', { target: path }) })
    } catch (e) {
      toast.error(errorText(e))
    }
    setBusy(null)
  }

  return (
    <Page title={t('nav.hw.export.title')} subtitle={t('export.subtitle')}>
      <Card>
        <SettingRow title={t('export.anonymize')} hint={t('export.anonymizeHint')}>
          <Toggle label={t('export.anonymize')} checked={anonymize} onChange={setAnonymize} />
        </SettingRow>
      </Card>
      <div className="grid items-start gap-5 lg:grid-cols-[1fr_300px]">
        <Card title={t('export.preview')}>
          {report ? (
            <canvas ref={canvas} role="img" aria-label={t('export.previewLabel')} className="w-full rounded-lg border border-line" />
          ) : q.error ? (
            <ErrorNote error={q.error} onRetry={() => void q.refresh()} />
          ) : (
            <Loading text={t('export.loading')} />
          )}
        </Card>
        <Card title={t('export.saveAs')}>
          <div className="flex flex-col gap-2.5">
            <Button icon={FileText} variant="primary" busy={busy === 'html'} disabled={!report} onClick={() => void save('html')}>
              {t('export.html')}
            </Button>
            <Button icon={ImageIcon} busy={busy === 'png'} disabled={!report} onClick={() => void save('png')}>
              {t('export.png')}
            </Button>
            <Button icon={Braces} busy={busy === 'json'} disabled={!report} onClick={() => void save('json')}>
              {t('export.json')}
            </Button>
          </div>
          <p className="mt-4 text-[13px] text-mute">{t('export.formatHint')}</p>
          {!anonymize && (
            <div className="mt-4">
              <Note>{t('export.share')}</Note>
            </div>
          )}
        </Card>
      </div>
    </Page>
  )
}
