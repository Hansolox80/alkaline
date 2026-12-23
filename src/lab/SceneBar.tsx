import { X } from 'lucide-react'
import type { ReactNode } from 'react'
import { IconButton, Logo } from '@/components/ui'
import { useI18n } from '@/i18n'

/** Title bar of the 3D windows: live readings and the button to close. */
export function SceneBar({ title, items, onClose }: { title: string; items: [label: string, value: ReactNode][]; onClose: () => void }) {
  const { t } = useI18n()
  return (
    <header data-tauri-drag-region className="flex h-11 shrink-0 items-center gap-3 border-b border-line bg-chrome pr-2 pl-4">
      <Logo size={18} />
      <span className="font-semibold">alkaline</span>
      <span className="text-mute">{title}</span>
      <dl className="pointer-events-none ml-auto flex items-center gap-5 pr-2">
        {items.map(([label, value]) => (
          <div key={label} className="flex items-baseline gap-1.5">
            <dt className="text-[12.5px] text-mute">{label}</dt>
            <dd className="num font-medium">{value}</dd>
          </div>
        ))}
      </dl>
      <IconButton icon={X} label={t('lab.close')} onClick={onClose} />
    </header>
  )
}

/** Message in the center of the window while the scene doesn't show up. */
export function SceneMessage({ children }: { children: ReactNode }) {
  return <div className="absolute inset-0 flex items-center justify-center text-[14px] text-mute">{children}</div>
}
