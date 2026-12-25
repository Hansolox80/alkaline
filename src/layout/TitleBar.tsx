import { Copy, Minus, Moon, Search, Settings, ShieldCheck, ShieldOff, Square, Sun, X } from 'lucide-react'
import { useEffect, useState, type ReactNode } from 'react'
import { IconButton, Logo, cn } from '@/components/ui'
import { useI18n } from '@/i18n'
import { toggleTheme, useApp } from '@/lib/app'
import { api } from '@/lib/ipc'
import { elevate, SETTINGS, toggleSettings, useTab } from '@/lib/nav'
import { useTheme } from '@/lib/theme'
import { paletteOpen } from './CommandPalette'

function WindowButton({ label, onClick, danger, children }: { label: string; onClick: () => void; danger?: boolean; children: ReactNode }) {
  return (
    <button
      type="button"
      aria-label={label}
      onClick={onClick}
      className={cn(
        'flex h-full w-[46px] items-center justify-center text-mute transition-colors duration-100',
        danger ? 'hover:bg-[#c42b1c] hover:text-white' : 'hover:bg-pill hover:text-ink',
      )}
    >
      {children}
    </button>
  )
}

function Gear() {
  const { t } = useI18n()
  const on = useTab() === SETTINGS
  return (
    <IconButton
      icon={Settings}
      label={on ? t('titlebar.leaveSettings') : t('titlebar.settings')}
      aria-label={t('titlebar.settings')}
      aria-pressed={on}
      onClick={toggleSettings}
      className={on ? 'bg-pill text-ink' : ''}
    />
  )
}

/** `plain` = without search, Full Mode and settings, which make no sense during the setup. */
export function TitleBar({ plain }: { plain: boolean }) {
  const { t } = useI18n()
  const app = useApp()
  const theme = useTheme()
  const [maximized, setMaximized] = useState(false)

  useEffect(() => {
    // The resize event covers maximizing from the keyboard, Windows snapping and double-clicking the bar.
    let timer: ReturnType<typeof setTimeout> | undefined
    const sync = () => {
      clearTimeout(timer)
      timer = setTimeout(() => void api('app.window', { action: 'state' }).then(setMaximized, () => undefined), 80)
    }
    sync()
    window.addEventListener('resize', sync)
    return () => {
      clearTimeout(timer)
      window.removeEventListener('resize', sync)
    }
  }, [])

  const act = (action: 'minimize' | 'toggleMaximize' | 'close') => () =>
    void api('app.window', { action }).then((m) => action === 'toggleMaximize' && setMaximized(m), () => undefined)

  return (
    <header data-tauri-drag-region className="relative z-30 grid h-11 shrink-0 grid-cols-[1fr_minmax(280px,460px)_1fr] items-center border-b border-line bg-chrome">
      <div data-tauri-drag-region className="flex h-full items-center gap-2.5 pl-4 text-[13px] text-mute">
        <Logo size={16} stroke={1.7} />
        <span className="pointer-events-none">alkaline</span>
      </div>

      {plain ? (
        <div data-tauri-drag-region className="h-full" />
      ) : (
        <button
          type="button"
          onClick={() => paletteOpen.set(true)}
          className="flex h-[30px] w-full items-center gap-2.5 rounded-lg border border-line bg-canvas/60 px-3 text-[13px] text-mute transition-colors hover:border-line-strong"
        >
          <Search size={14} strokeWidth={1.9} aria-hidden />
          <span className="flex-1 text-left">{t('titlebar.search')}</span>
          <kbd className="rounded-md border border-line bg-pill px-1.5 py-px font-sans text-[11px]">Ctrl + K</kbd>
        </button>
      )}

      <div data-tauri-drag-region className="flex h-full items-center justify-end">
        {app && !plain && (
          <button
            type="button"
            disabled={app.elevated}
            onClick={() => void elevate()}
            data-tip={app.elevated ? t('titlebar.fullTip') : t('titlebar.standardTip')}
            className="mr-1 inline-flex h-7 items-center gap-1.5 rounded-lg px-2 text-[12.5px] text-mute hover:bg-pill-hover hover:text-ink disabled:cursor-default disabled:hover:bg-transparent disabled:hover:text-mute"
          >
            {app.elevated ? <ShieldCheck size={15} className="text-ok-2" aria-hidden /> : <ShieldOff size={15} aria-hidden />}
            {app.elevated ? t('sensor.admin') : t('titlebar.standard')}
          </button>
        )}
        {!plain && <Gear />}
        <IconButton icon={theme === 'dark' ? Sun : Moon} label={theme === 'dark' ? t('titlebar.light') : t('titlebar.dark')} onClick={() => void toggleTheme()} className="mr-1.5" />
        <WindowButton label={t('titlebar.minimize')} onClick={act('minimize')}>
          <Minus size={16} strokeWidth={1.5} />
        </WindowButton>
        <WindowButton label={maximized ? t('titlebar.restore') : t('titlebar.maximize')} onClick={act('toggleMaximize')}>
          {maximized ? <Copy size={13} strokeWidth={1.6} className="-scale-x-100" /> : <Square size={13} strokeWidth={1.6} />}
        </WindowButton>
        <WindowButton label={t('titlebar.close')} onClick={act('close')} danger>
          <X size={16} strokeWidth={1.5} />
        </WindowButton>
      </div>
    </header>
  )
}
