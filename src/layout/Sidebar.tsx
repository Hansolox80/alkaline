import { Cpu, History, MemoryStick, Microchip, PanelLeftClose, PanelLeftOpen, type LucideIcon } from 'lucide-react'
import type { ReactNode } from 'react'
import { IconButton, LiveText, Logo, cn } from '@/components/ui'
import { useI18n } from '@/i18n'
import { setConfig, useConfig } from '@/lib/app'
import { num, tempShort } from '@/lib/format'
import { go, useTab } from '@/lib/nav'
import { primaryGpu, useLive, useReading } from '@/lib/telemetry'
import { PILLARS, pillarOf, titleOf, type Pillar } from '@/modules/registry'

/** Last tab visited in each pillar, to come back to the same place. */
const lastOf = new Map<string, string>()
/** Not a place to work in: it stays apart, at the bottom. */
const SETTINGS = PILLARS[PILLARS.length - 1]!

export function Sidebar() {
  const { t } = useI18n()
  const tab = useTab()
  const collapsed = useConfig()?.sidebarCollapsed ?? false
  const current = pillarOf(tab)
  lastOf.set(current.id, tab)

  return (
    <aside className={cn('flex shrink-0 flex-col border-r border-line bg-chrome transition-[width] duration-150', collapsed ? 'w-[68px]' : 'w-[250px]')}>
      <div className={cn('group flex h-[60px] shrink-0 items-center border-b border-line', collapsed ? 'justify-center' : 'gap-3 pr-2 pl-5')}>
        {!collapsed && (
          <>
            <Logo size={26} stroke={1.35} />
            <span className="flex-1 text-[17px] font-semibold tracking-[-0.01em]">alkaline</span>
          </>
        )}
        <IconButton
          icon={collapsed ? PanelLeftOpen : PanelLeftClose}
          label={collapsed ? t('sidebar.expand') : t('sidebar.collapse')}
          onClick={() => void setConfig({ sidebarCollapsed: !collapsed })}
          className={collapsed ? '' : 'opacity-0 group-hover:opacity-100 focus-visible:opacity-100'}
        />
      </div>

      <nav aria-label={t('sidebar.sections')} className="flex min-h-0 flex-1 flex-col">
        <div className={cn('flex min-h-0 flex-1 flex-col gap-1 overflow-y-auto py-3', collapsed ? 'items-center [scrollbar-gutter:stable_both-edges]' : 'pl-2.5 [scrollbar-gutter:stable]')}>
          {PILLARS.slice(0, -1).map((p) => (
            <Section key={p.id} pillar={p} active={p.id === current.id} collapsed={collapsed} />
          ))}
        </div>
        <div className={cn('flex shrink-0 flex-col border-t border-line py-2.5', collapsed ? 'items-center' : 'px-2.5')}>
          <Section pillar={SETTINGS} active={SETTINGS.id === current.id} collapsed={collapsed} />
        </div>
      </nav>

      {!collapsed && <Telemetry />}
    </aside>
  )
}

function Section({ pillar: p, active, collapsed }: { pillar: Pillar; active: boolean; collapsed: boolean }) {
  const { t } = useI18n()
  const title = titleOf(t, p.id)
  return (
    <button
      type="button"
      aria-current={active ? 'page' : undefined}
      aria-label={title}
      data-tip={collapsed ? title : undefined}
      data-tip-side="right"
      onClick={() => go(lastOf.get(p.id) ?? p.tabs[0].id)}
      className={cn(
        'flex h-[38px] shrink-0 items-center rounded-lg text-[13.5px] transition-colors duration-100',
        collapsed ? 'w-11 justify-center' : 'gap-3 px-3 text-left',
        active ? 'bg-pill text-ink' : 'text-mute hover:bg-pill-hover hover:text-ink',
      )}
    >
      <p.icon size={17} strokeWidth={1.6} aria-hidden className="shrink-0" />
      {!collapsed && <span className="truncate">{title}</span>}
    </button>
  )
}

function Line({ icon: Icon, name, children }: { icon: LucideIcon; name: string; children: ReactNode }) {
  return (
    <div className="flex items-center gap-2.5 text-[13px]">
      <Icon size={15} strokeWidth={1.6} className="shrink-0 text-mute" aria-hidden />
      <span className="shrink-0">{name}</span>
      <span className="num ml-auto truncate text-mute">{children}</span>
    </div>
  )
}

const percent = (v: number) => `${num(v)}%`
const gb = (b: number) => num(b / 1024 ** 3, 1)

function Telemetry() {
  const { t } = useI18n()
  const stale = useLive((l) => l.stale)
  const asleep = useReading((s) => primaryGpu(s)?.asleep)
  const ram = useReading((s) => `${gb(s.ram.used)} / ${gb(s.ram.total)} GB`)
  return (
    <footer className={cn('flex shrink-0 flex-col gap-3 border-t border-line px-5 py-4', stale && 'opacity-50')}>
      <Line icon={Cpu} name="CPU">
        <LiveText of={(s) => s.cpu.temp} format={tempShort} /> · <LiveText of={(s) => s.cpu.load} format={percent} />
      </Line>
      <Line icon={Microchip} name="GPU">
        {asleep ? (
          <span data-tip={t('sidebar.gpuIdle')}>{t('sidebar.idle')}</span>
        ) : (
          <>
            <LiveText of={(s) => primaryGpu(s)?.temp} format={tempShort} /> · <LiveText of={(s) => primaryGpu(s)?.load} format={percent} />
          </>
        )}
      </Line>
      <Line icon={MemoryStick} name="RAM">
        {ram ?? '—'}
      </Line>
      <Recorder />
    </footer>
  )
}

function Recorder() {
  const { t } = useI18n()
  const bb = useReading((s) => s.blackbox)
  return (
    <button type="button" onClick={() => go('overview.blackbox')} className="group text-left">
      <Line icon={History} name={t('sidebar.blackbox')}>
        <span className={cn('group-hover:text-ink', !!bb?.recentIncident && 'text-warn')}>
          {bb ? (bb.recentIncident ? t('sidebar.incident') : bb.recording ? t('sidebar.active') : t('sidebar.off')) : '—'}
        </span>
      </Line>
    </button>
  )
}
