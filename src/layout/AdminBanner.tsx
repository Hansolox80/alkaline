import { ShieldCheck, UserRound, X, type LucideIcon } from 'lucide-react'
import { useState, type ReactNode } from 'react'
import { Button, IconButton } from '@/components/ui'
import { useApp } from '@/lib/app'
import { elevate } from '@/lib/nav'

/** Convite discreto para o modo completo e, se o app abriu com a conta de outra pessoa, o que isso muda. */
export function AdminBanner() {
  const app = useApp()
  if (!app) return null
  const other = app.otherAccount
  return (
    <>
      {other && (
        <Banner id="conta" icon={UserRound}>
          O alkaline está aberto com a conta {other.app}. Ajustes pessoais, como mouse e barra de jogos, valem para ela, e não para a sua ({other.person}).
        </Banner>
      )}
      {!app.elevated && (
        <Banner
          id="admin"
          icon={ShieldCheck}
          action={
            <Button size="sm" onClick={() => void elevate()}>
              Desbloquear modo completo (Reiniciar como Admin)
            </Button>
          }
        >
          Alguns sensores e ajustes exigem Administrador. O restante funciona normalmente.
        </Banner>
      )}
    </>
  )
}

/** Dispensado até o próximo início do app. */
function Banner({ id, icon: Icon, action, children }: { id: string; icon: LucideIcon; action?: ReactNode; children: ReactNode }) {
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
        label="Dispensar"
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
