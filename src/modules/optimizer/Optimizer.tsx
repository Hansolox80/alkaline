import { Undo2 } from 'lucide-react'
import { useState } from 'react'
import { ask, Button, Empty, Fold, Folds, Page, Resolve, SearchInput, Segmented } from '@/components/ui'
import { useI18n } from '@/i18n'
import { loadApp } from '@/lib/app'
import { fail } from '@/lib/fail'
import { facts } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { toast } from '@/lib/toast'
import type { OptimizerStatus } from '@/types/ipc'
import { Background } from './Background'
import { Profiles } from './Profiles'
import { sections, type Filter } from './rows'
import { Tool } from './Tools'
import { Tweak } from './Tweak'

export default function OptimizerPage() {
  const { t } = useI18n()
  const q = useApi('optimizer.status', undefined, { every: 15_000 })
  const changes = q.data?.changes ?? 0
  const refresh = async () => void (await Promise.all([q.refresh(), loadApp()]))
  const restore = async () => {
    if (!(await ask({ title: t('optimizer.restoreAsk'), body: t('restore.askBody', { n: changes }), confirm: t('optimizer.restoreAll') }))) return
    try {
      const r = await api('optimizer.undoAll')
      if (r.errors.length) toast.error(t('restore.someFailed', { n: r.count, list: r.errors.join('; ') }))
      else toast.ok(`${t('restore.restored', { n: r.count })}.`)
    } catch (e) {
      fail(e)
    }
    await refresh()
  }
  return (
    <Page
      title={t('optimizer.title')}
      subtitle={t('optimizer.subtitle')}
      action={
        <Button icon={Undo2} disabled={!changes} onClick={() => void restore()}>
          {t('optimizer.restoreAll')}
        </Button>
      }
    >
      <Resolve q={q} loading={t('optimizer.loading')}>
        {(d) => (
          <>
            <Profiles d={d} onChange={refresh} />
            <Groups d={d} onChange={refresh} />
          </>
        )}
      </Resolve>
      <Background />
    </Page>
  )
}

/** The six groups, closed. A search or a filter opens the ones that have something. */
function Groups({ d, onChange }: { d: OptimizerStatus; onChange: () => Promise<void> }) {
  const { t } = useI18n()
  const [text, setText] = useState('')
  const [filter, setFilter] = useState<Filter>('all')
  const looking = filter !== 'all' || text.trim() !== ''
  const found = sections(d.tweaks, filter, text, (x) => `${t(`optimizer.tool.${x}`)} ${t(`optimizer.tool.${x}.words`)}`)
  return (
    <section className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-3">
        <SearchInput className="w-64" value={text} onChange={setText} placeholder={t('optimizer.find')} />
        <Segmented
          label={t('optimizer.show')}
          value={filter}
          onChange={setFilter}
          options={[
            { value: 'all', label: t('optimizer.filter.all') },
            { value: 'safe', label: t('optimizer.filter.safe'), tip: t('optimizer.level.safeTip') },
            { value: 'advanced', label: t('optimizer.filter.advanced'), tip: t('optimizer.level.advancedTip') },
          ]}
        />
      </div>
      {found.length ? (
        <Folds>
          {found.map((s) => {
            const hint = [t('optimizer.groupHint', { on: s.on, n: s.total }), ...s.tools.map((x) => t(`optimizer.tool.${x}`))]
            return (
              <Fold
                key={s.group}
                id={`optimizer-${s.group}`}
                title={t(`optimizer.group.${s.group}`)}
                hint={facts(hint)}
                pinned={looking}
                many
              >
                {s.rows.length > 0 && (
                  <ul>
                    {s.rows.map((x) => (
                      <Tweak key={x.id} x={x} onChange={onChange} />
                    ))}
                  </ul>
                )}
                {s.tools.map((x) => (
                  <Tool key={x} id={x} onChange={onChange} />
                ))}
              </Fold>
            )
          })}
        </Folds>
      ) : (
        <Empty title={t('optimizer.noneFound')} />
      )}
    </section>
  )
}
