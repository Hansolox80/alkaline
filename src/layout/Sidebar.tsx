import { Cpu, History, MemoryStick, Microchip, PanelLeftClose, PanelLeftOpen, type LucideIcon } from 'lucide-react'
import type { ReactNode } from 'react'
import { IconButton, Logo, SensorText, cn } from '@/components/ui'
import { setConfig, useConfig } from '@/lib/app'
import { num } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import { go, useTab } from '@/lib/nav'
import { primaryGpu, useLive } from '@/lib/telemetry'
import { PILLARS, pillarOf } from '@/modules/registry'

/** Última aba visitada em cada pilar, para voltar ao mesmo lugar. */
const lastOf = new Map<string, string>()

export function Sidebar() {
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
          label={collapsed ? 'Expandir menu' : 'Recolher menu'}
          onClick={() => void setConfig({ sidebarCollapsed: !collapsed })}
          className={collapsed ? '' : 'opacity-0 group-hover:opacity-100 focus-visible:opacity-100'}
        />
      </div>

      <nav aria-label="Seções" className={cn('flex flex-1 flex-col gap-1 overflow-y-auto py-3', collapsed ? 'items-center' : 'px-2.5')}>
        {PILLARS.filter((p) => p.tabs.length).map((p) => {
          const active = p.id === current.id
          return (
            <button
              key={p.id}
              type="button"
              aria-current={active ? 'page' : undefined}
              aria-label={p.title}
              data-tip={collapsed ? p.title : undefined}
              onClick={() => go(lastOf.get(p.id) ?? p.tabs[0]!.id)}
              className={cn(
                'flex h-[38px] items-center rounded-lg text-[13.5px] transition-colors duration-100',
                collapsed ? 'w-11 justify-center' : 'gap-3 px-3 text-left',
                active ? 'bg-pill text-ink' : 'text-mute hover:bg-pill-hover hover:text-ink',
              )}
            >
              <p.icon size={17} strokeWidth={1.6} aria-hidden className="shrink-0" />
              {!collapsed && <span className="truncate">{p.title}</span>}
            </button>
          )
        })}
      </nav>

      {!collapsed && <Telemetry />}
    </aside>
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

function Telemetry() {
  const { snapshot: s, stale } = useLive()
  const g = primaryGpu(s)
  const bb = useApi('blackbox.status', undefined, { every: 5000 }).data
  const gb = (b: number) => num(b / 1024 ** 3, 1)
  return (
    <footer className={cn('flex shrink-0 flex-col gap-3 border-t border-line px-5 py-4', stale && 'opacity-50')}>
      <Line icon={Cpu} name="CPU">
        <SensorText value={s?.cpu.temp} format={(v) => `${num(v)}°C`} /> · <SensorText value={s?.cpu.load} format={(v) => `${num(v)}%`} />
      </Line>
      <Line icon={Microchip} name="GPU">
        {g?.asleep ? (
          <span data-tip="A GPU dedicada está em repouso para economizar bateria. O alkaline não a acorda.">em repouso</span>
        ) : (
          <>
            <SensorText value={g?.temp} format={(v) => `${num(v)}°C`} /> · <SensorText value={g?.load} format={(v) => `${num(v)}%`} />
          </>
        )}
      </Line>
      <Line icon={MemoryStick} name="RAM">
        {s ? `${gb(s.ram.used)} / ${gb(s.ram.total)} GB` : '—'}
      </Line>
      <button type="button" onClick={() => go('overview.blackbox')} className="group text-left">
        <Line icon={History} name="Caixa-Preta">
          <span className={cn('group-hover:text-ink', !!bb?.recentIncident && 'text-warn')}>
            {bb ? (bb.recentIncident ? 'Houve queda' : bb.recording ? 'Ativo' : 'Desligado') : '—'}
          </span>
        </Line>
      </button>
    </footer>
  )
}
