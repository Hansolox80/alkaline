import { ShieldCheck, X } from 'lucide-react'
import { useState } from 'react'
import { Button, IconButton } from '@/components/ui'
import { useApp } from '@/lib/app'
import { elevate } from '@/lib/nav'

const KEY = 'alkaline.banner'

/** Convite discreto para o modo completo. Dispensado até o próximo início do app. */
export function AdminBanner() {
  const app = useApp()
  const [hidden, setHidden] = useState(() => sessionStorage.getItem(KEY) === '1')
  if (!app || app.elevated || hidden) return null
  return (
    <div className="flex h-11 shrink-0 items-center gap-3 border-b border-line bg-chrome/60 pr-4 pl-8 text-[13px] text-mute">
      <ShieldCheck size={15} strokeWidth={1.7} aria-hidden />
      <span className="min-w-0 flex-1 truncate">Alguns sensores e ajustes exigem Administrador. O restante funciona normalmente.</span>
      <Button size="sm" onClick={() => void elevate()}>
        Desbloquear modo completo (Reiniciar como Admin)
      </Button>
      <IconButton
        icon={X}
        label="Dispensar"
        size={14}
        className="size-7"
        onClick={() => {
          sessionStorage.setItem(KEY, '1')
          setHidden(true)
        }}
      />
    </div>
  )
}
