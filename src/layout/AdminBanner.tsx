import { ShieldCheck, UserRound, X, type LucideIcon } from 'lucide-react'
import { useState, type ReactNode } from 'react'
import { Button, IconButton } from '@/components/ui'
import { useI18n } from '@/i18n'
import { useApp } from '@/lib/app'
import { elevate } from '@/lib/nav'

/** Quiet invitation to Full Mode and, if the app was opened with someone else's account, what that changes. */
export function AdminBanner() {
  const { t } = useI18n()
  const app = useApp()
  if (!app) return null
  const other = app.otherAccount
  return (
    <>
      {other && (
        <Banner id="account" icon={UserRound}>
          {t('banner.otherAccount', { app: other.app, person: other.person })}
        </Banner>
      )}
      {!app.elevated && (
        <Banner
          id="admin"
          icon={ShieldCheck}
          action={
            <Button size="sm" onClick={() => void elevate()}>
              {t('banner.unlock')}
            </Button>
          }
        >
          {t('banner.admin')}
        </Banner>
      )}
    </>
  )
}

/** Dismissed until the app starts again. */
function Banner({ id, icon: Icon, action, children }: { id: string; icon: LucideIcon; action?: ReactNode; children: ReactNode }) {
  const { t } = useI18n()
  const key = `alkaline.banner.${id}`
  const [hidden, setHidden] = useState(() => sessionStorage.getItem(key) === '1')
  if (hidden) return null
  return (
    <div className="flex min-h-11 shrink-0 items-center gap-3 border-b border-line bg-chrome/60 pr-4 pl-8 text-[13px] text-mute">
      <Icon size={15} strokeWidth={1.7} className="shrink-0" aria-hidden />
      <span className="min-w-0 flex-1 py-1.5">{children}</span>
      {action}
      <IconButton
        icon={X}
        label={t('common.dismiss')}
        size={14}
        className="size-7"
        onClick={() => {
          sessionStorage.setItem(key, '1')
          setHidden(true)
        }}
      />
    </div>
  )
}
