import { History, ShieldPlus, Undo2 } from 'lucide-react'
import { useState } from 'react'
import { Diff } from '@/components/Diff'
import { Badge, Button, Card, Empty, Note, Page, Resolve, ask, useGrowing } from '@/components/ui'
import { useI18n, type PlainKey } from '@/i18n'
import { loadApp, openExternal, useApp } from '@/lib/app'
import { fail } from '@/lib/fail'
import { dateTime, facts } from '@/lib/format'
import { api, errorText, useApi } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import { toast } from '@/lib/toast'
import type { ChangeEntry, RestorePoints } from '@/types/ipc'

/** Name of each module as people know it in the interface. The tabs of local AI have the names of other ones. */
const MODULES: Record<string, PlainKey | [PlainKey, PlainKey]> = {
  overview: 'restore.audit',
  assistant: 'nav.overview.newpc.title',
  optimizer: 'nav.tools.optimizer.title',
  startup: 'nav.tools.startup.title',
  usbcom: 'nav.tools.usbcom.title',
  tuning: 'nav.bench.tuning.title',
  eco: 'nav.bench.eco.title',
  fans: 'nav.bench.fans.title',
  profiles: 'restore.profiles',
  drivers: 'nav.tools.drivers.title',
  remote: 'nav.tools.remote.title',
  ai_env: ['nav.ai.title', 'nav.ai.engines.title'],
  ai_mode: ['nav.ai.title', 'nav.ai.optimize.title'],
  ai_share: ['nav.ai.title', 'nav.ai.api.title'],
  autostart: 'restore.autostart',
}

export default function Changes() {
  const { t } = useI18n()
  const q = useApi('app.changes')
  const lost = useApp()?.lostHistory
  const [busy, setBusy] = useState<number | 'all' | null>(null)
  const list = q.data ?? []
  const [most, end] = useGrowing(list.length)
  const active = list.filter((c) => c.status !== 'reverted')

  const after = async () => {
    setBusy(null)
    await Promise.all([q.refresh(), loadApp()])
  }

  const revert = async (c: ChangeEntry) => {
    setBusy(c.id)
    try {
      await api('app.revert', { id: c.id })
      toast.ok(c.needsReboot ? t('restore.doneReboot') : t('restore.done'))
    } catch (e) {
      fail(e)
    }
    await after()
  }

  const revertAll = async () => {
    const ok = await ask({
      title: t('restore.askTitle'),
      body: t('restore.askBody', { n: active.length }),
      confirm: t('restore.all'),
    })
    if (!ok) return
    setBusy('all')
    try {
      const r = await api('app.revertAll')
      if (r.errors.length) toast.error(t('restore.someFailed', { n: r.count, list: r.errors.join('; ') }))
      else toast.ok(`${t('restore.restored', { n: r.count })}.`)
    } catch (e) {
      toast.error(errorText(e))
    }
    await after()
  }

  return (
    <Page
      title={t('restore.title')}
      subtitle={t('restore.subtitle')}
      action={
        <Button variant="primary" icon={Undo2} busy={busy === 'all'} disabled={!active.length || busy !== null} onClick={() => void revertAll()}>
          {t('restore.button')}
        </Button>
      }
    >
      {lost && (
        <Note
          tone="warn"
          action={
            <Button size="sm" onClick={() => void api('app.reveal', { target: lost }).catch((e) => toast.error(errorText(e)))}>
              {t('restore.showFile')}
            </Button>
          }
        >
          {t('restore.lost')}
        </Note>
      )}
      <Resolve q={q}>
        {() =>
          list.length === 0 ? (
            <Card>
              <Empty icon={History} title={t('restore.none')}>
                {t('restore.noneHint')}
              </Empty>
            </Card>
          ) : (
            <Card title={active.length ? t('restore.active', { n: active.length }) : t('restore.noneActive')}>
              <ul>
                {list.slice(0, most).map((c) => (
                  <li key={c.id} className="border-b border-line-soft py-3 last:border-0 last:pb-0">
                    <div className="flex items-center gap-4">
                      <div className="min-w-0 flex-1">
                        <div className="truncate font-medium">{c.title}</div>
                        <div className="num truncate text-[13px] text-mute">
                          {facts([...[MODULES[c.module] ?? []].flat().map((name) => t(name)), dateTime(c.ts)])}
                        </div>
                      </div>
                      {c.status === 'reverted' ? (
                        <Badge>{t('restore.undone', { when: c.revertedTs ? t('restore.on', { when: dateTime(c.revertedTs) }) : '' })}</Badge>
                      ) : (
                        <>
                          {c.status === 'pending' && (
                            <Badge tone="warn" tip={t('restore.incompleteTip')}>
                              {t('restore.incomplete')}
                            </Badge>
                          )}
                          {c.drifted && (
                            <Badge tone="warn" tip={t('restore.driftedTip')}>
                              {t('restore.drifted')}
                            </Badge>
                          )}
                          <Button size="sm" icon={Undo2} busy={busy === c.id} disabled={busy !== null} onClick={() => void revert(c)}>
                            {t('restore.undo')}
                          </Button>
                        </>
                      )}
                    </div>
                    {c.status !== 'reverted' && <Diff lines={c.lines} most={3} className="mt-1.5 max-w-xl" />}
                  </li>
                ))}
              </ul>
              {end}
            </Card>
          )
        }
      </Resolve>
      <RestorePointsCard />
      <Note>{t('restore.fileNote')}</Note>
    </Page>
  )
}

/** Windows' own Restore Points: one more safety net, for the whole system. */
function RestorePointsCard() {
  const { t } = useI18n()
  const elevated = useApp()?.elevated ?? false
  const q = useApi('app.restorePoints', undefined, { enabled: elevated })
  const [busy, setBusy] = useState(false)
  const create = async () => {
    setBusy(true)
    try {
      const p = await api('app.createRestorePoint', { name: 'alkaline' })
      toast.ok(t('restore.pointCreated', { name: p.name }))
    } catch (e) {
      toast.error(errorText(e))
    }
    await q.refresh()
    setBusy(false)
  }
  return (
    <Card
      title={t('restore.points')}
      subtitle={t('restore.pointsHint')}
      action={
        elevated ? (
          <Button icon={ShieldPlus} busy={busy} onClick={() => void create()}>
            {busy ? t('restore.creating') : t('restore.create')}
          </Button>
        ) : (
          <Button icon={ShieldPlus} onClick={() => void elevate()}>
            {t('restore.createAsAdmin')}
          </Button>
        )
      }
    >
      {elevated ? (
        <Resolve q={q} loading={t('restore.loadingPoints')}>
          {(d) => <Points d={d} />}
        </Resolve>
      ) : (
        <p className="text-[13.5px] text-mute">{t('restore.pointsAdmin')}</p>
      )}
    </Card>
  )
}

function Points({ d }: { d: RestorePoints }) {
  const { t } = useI18n()
  if (d.enabled === false) {
    return (
      <Note
        tone="warn"
        action={
          <Button size="sm" onClick={() => void openExternal('SystemPropertiesProtection.exe')}>
            {t('restore.openProtection')}
          </Button>
        }
      >
        {t('restore.protectionOff')}
      </Note>
    )
  }
  if (!d.points.length) return <p className="text-[13.5px] text-mute">{t('restore.noPoints')}</p>
  return (
    <ul>
      {d.points.slice(0, 6).map((p) => (
        <li key={p.id} className="flex items-center justify-between gap-4 border-b border-line-soft py-2.5 last:border-0 last:pb-0">
          <span className="truncate">{p.name || t('restore.noName')}</span>
          <span className="num shrink-0 text-[13px] text-mute">{p.ts ? dateTime(p.ts) : t('restore.noDate')}</span>
        </li>
      ))}
    </ul>
  )
}
