import {
  Activity,
  ArrowDownUp,
  AudioLines,
  BatteryCharging,
  BookOpen,
  BrainCircuit,
  BrushCleaning,
  Bug,
  Cable,
  Camera,
  ChartNoAxesColumn,
  CircuitBoard,
  Cpu,
  Fan,
  FileOutput,
  Flame,
  Gamepad2,
  Gauge,
  HardDrive,
  History,
  Hourglass,
  Info,
  Joystick,
  Keyboard,
  Layers,
  LayoutGrid,
  Leaf,
  Library,
  Lightbulb,
  ListChecks,
  type LucideIcon,
  MemoryStick,
  MessagesSquare,
  Microchip,
  Monitor,
  MonitorSmartphone,
  Mouse,
  Package,
  PackageCheck,
  PieChart,
  Radar,
  Rocket,
  Scale,
  Settings,
  Shield,
  ShieldCheck,
  SlidersHorizontal,
  Smartphone,
  Sparkles,
  Thermometer,
  Timer,
  Trophy,
  Turtle,
  Usb,
  Users,
  Waypoints,
  Wifi,
  Wrench,
  Zap,
} from 'lucide-react'
import { lazy, type ComponentType } from 'react'
import { loadPart, type I18n } from '@/i18n'

type View = Promise<{ default: ComponentType }>

/** Names, descriptions and search words live in the dictionaries, under `nav.<id>`. */
const tab = <I extends string>(id: I, icon: LucideIcon, load: () => View) => ({ id, icon, view: lazy(load) })

/** The texts of the Local AI pillar arrive with its first screen. */
const ai = (load: () => View) => () => Promise.all([load(), loadPart('ai')]).then(([view]) => view)

export const PILLARS = [
  {
    id: 'overview',
    icon: LayoutGrid,
    tabs: [
      tab('overview.panel', LayoutGrid, () => import('./overview/Panel')),
      tab('overview.newpc', ListChecks, () => import('./assistant/NewPc')),
      tab('overview.blackbox', History, () => import('./blackbox/Blackbox')),
    ],
  },
  {
    id: 'hw',
    icon: Cpu,
    tabs: [
      tab('hw.system', CircuitBoard, () => import('./system/System')),
      tab('hw.buses', Cable, () => import('./system/Buses')),
      tab('hw.sensors', Thermometer, () => import('./sensors/Sensors')),
      tab('hw.gpu', Microchip, () => import('./gpu/Gpu')),
      tab('hw.disks', HardDrive, () => import('./disks/Disks')),
      tab('hw.energy', BatteryCharging, () => import('./energy/Energy')),
      tab('hw.throttling', Turtle, () => import('./throttling/Throttling')),
      tab('hw.memory', MemoryStick, () => import('./activity/Memory')),
      tab('hw.usage', Users, () => import('./activity/Usage')),
      tab('hw.crashes', Bug, () => import('./crashes/Crashes')),
      tab('hw.latency', Timer, () => import('./latency/Latency')),
      tab('hw.export', FileOutput, () => import('./export/Export')),
    ],
  },
  {
    id: 'games',
    icon: Gamepad2,
    tabs: [
      tab('games.fps', Gauge, () => import('./estimate/Estimate')),
      tab('games.bottleneck', Scale, () => import('./bottleneck/Bottleneck')),
      tab('games.overlay', Layers, () => import('./overlay/Overlay')),
      tab('games.profiles', SlidersHorizontal, () => import('./profiles/Profiles')),
      tab('games.library', Library, () => import('./library/Library')),
    ],
  },
  {
    id: 'bench',
    icon: Activity,
    tabs: [
      tab('bench.stress', Flame, () => import('./stress/Stress')),
      tab('bench.ram', MemoryStick, () => import('./ramtest/RamTest')),
      tab('bench.benchmarks', Trophy, () => import('./bench/Benchmarks')),
      tab('bench.snapshots', Camera, () => import('./snapshots/Snapshots')),
      tab('bench.tuning', Zap, () => import('./tuning/Tuning')),
      tab('bench.fans', Fan, () => import('./fans/Fans')),
      tab('bench.eco', Leaf, () => import('./eco/Eco')),
      tab('bench.stability', ShieldCheck, () => import('./stress/Stability')),
      tab('bench.bios', BookOpen, () => import('./bios/Bios')),
    ],
  },
  {
    id: 'net',
    icon: Wifi,
    tabs: [
      tab('net.lag', Radar, () => import('./network/Lag')),
      tab('net.bufferbloat', Gauge, () => import('./network/Bloat')),
      tab('net.usage', ArrowDownUp, () => import('./network/NetUsage')),
      tab('net.ping', Hourglass, () => import('./network/Ping')),
      tab('net.lan', MonitorSmartphone, () => import('./network/Lan')),
      tab('net.monitor', Monitor, () => import('./peripherals/Monitor')),
      tab('net.mouse', Mouse, () => import('./peripherals/Mouse')),
      tab('net.keyboard', Keyboard, () => import('./peripherals/Keyboard')),
      tab('net.gamepad', Joystick, () => import('./peripherals/Gamepad')),
      tab('net.audio', AudioLines, () => import('./peripherals/Audio')),
    ],
  },
  {
    id: 'tools',
    icon: Wrench,
    tabs: [
      tab('tools.optimizer', Sparkles, () => import('./optimizer/Optimizer')),
      tab('tools.cleaner', BrushCleaning, () => import('./cleaner/Cleaner')),
      tab('tools.diskmap', PieChart, () => import('./diskmap/DiskMap')),
      tab('tools.startup', Rocket, () => import('./startup/Startup')),
      tab('tools.drivers', PackageCheck, () => import('./drivers/Drivers')),
      tab('tools.usbcom', Usb, () => import('./usbcom/UsbCom')),
      tab('tools.rgb', Lightbulb, () => import('./rgb/Rgb')),
      tab('tools.remote', Smartphone, () => import('./remote/Remote')),
      tab('tools.changes', History, () => import('./app/Changes')),
    ],
  },
  {
    id: 'ai',
    icon: BrainCircuit,
    tabs: [
      tab('ai.readiness', Gauge, ai(() => import('./ai/Readiness'))),
      tab('ai.engines', Cpu, ai(() => import('./ai/Engines'))),
      tab('ai.models', Library, ai(() => import('./ai/Models'))),
      tab('ai.bench', ChartNoAxesColumn, ai(() => import('./ai/Bench'))),
      tab('ai.playground', MessagesSquare, ai(() => import('./ai/Playground'))),
      tab('ai.optimize', Shield, ai(() => import('./ai/Optimize'))),
      tab('ai.api', Waypoints, ai(() => import('./ai/Api'))),
      tab('ai.guides', BookOpen, ai(() => import('./ai/Guides'))),
    ],
  },
  // The last one stays at the bottom of the sidebar, apart from the tools.
  {
    id: 'settings',
    icon: Settings,
    tabs: [
      tab('settings.general', SlidersHorizontal, () => import('./app/General')),
      tab('settings.components', Package, () => import('./app/Components')),
      tab('settings.permissions', ShieldCheck, () => import('./app/Permissions')),
      tab('settings.about', Info, () => import('./app/About')),
    ],
  },
] as const

export type Pillar = (typeof PILLARS)[number]
/** "pillar.tab" */
export type TabId = Pillar['tabs'][number]['id']
export interface TabDef {
  id: TabId
  icon: LucideIcon
  view: ComponentType
}

export const TABS: readonly TabDef[] = PILLARS.flatMap((p): readonly TabDef[] => p.tabs)

export const findTab = (id: string): TabDef | undefined => TABS.find((x) => x.id === id)
export const pillarOf = (tabId: string): Pillar => PILLARS.find((p) => tabId.startsWith(`${p.id}.`)) ?? PILLARS[0]

export const titleOf = (t: I18n['t'], id: TabId | Pillar['id']): string => t(`nav.${id}.title`)
