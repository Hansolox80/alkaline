import { ExternalLink, FolderOpen, Power } from 'lucide-react'
import { Button, Card, KV, Loading, Note, Page, SettingRow, ask } from '@/components/ui'
import { useI18n, type PlainKey } from '@/i18n'
import { openExternal, useApp } from '@/lib/app'
import { fail } from '@/lib/fail'
import { api } from '@/lib/ipc'
import type { AppInfo } from '@/types/ipc'

const PACKAGES = { installed: 'settings.installed', portable: 'settings.portable', loose: 'settings.loose' } as const satisfies Record<AppInfo['package'], PlainKey>

export default function About() {
  const { t } = useI18n()
  const app = useApp()
  if (!app) return <Loading />
  const show = (target: string) => void api('app.reveal', { target }).catch(fail)
  const quit = async () => {
    const ok = await ask({ title: t('settings.quitTitle'), body: t('settings.quitBody'), confirm: t('settings.quit') })
    if (ok) void api('app.window', { action: 'quit' }).catch(fail)
  }
  return (
    <Page title={t('nav.settings.about.title')} subtitle={t('settings.offline')}>
      <Card
        title={t('settings.about')}
        action={
          <Button icon={ExternalLink} onClick={() => void openExternal(app.brand.repository)}>
            {t('settings.project')}
          </Button>
        }
      >
        <KV
          rows={[
            [t('common.version'), app.brand.display],
            [t('settings.package'), t(PACKAGES[app.package])],
            [t('settings.mode'), app.elevated ? t('settings.fullMode') : t('settings.standardMode')],
            ['WebView2', app.webview],
          ]}
        />
      </Card>

      <Card
        title={t('settings.data')}
        action={
          <Button icon={FolderOpen} onClick={() => show(app.dataDir)}>
            {t('settings.openData')}
          </Button>
        }
      >
        <KV rows={[[t('settings.dataDir'), app.dataDir], app.undoDir !== null && [t('settings.undoDir'), app.undoDir]]} />
        {app.undoDir && <p className="mt-4 text-[13px] text-mute">{t('settings.portableHint')}</p>}
      </Card>

      <Card title={t('settings.diagnostics')}>
        {app.errorLog ? (
          <Note
            tone="warn"
            action={
              <Button size="sm" onClick={() => show(app.errorLog!)}>
                {t('restore.showFile')}
              </Button>
            }
          >
            {t('settings.internalError')}
          </Note>
        ) : (
          <p className="text-mute">{t('settings.noErrors')}</p>
        )}
      </Card>

      <Card>
        <SettingRow title={t('settings.quitAll')} hint={t('settings.quitBody')}>
          <Button icon={Power} onClick={() => void quit()}>
            {t('settings.quit')}
          </Button>
        </SettingRow>
      </Card>
    </Page>
  )
}
