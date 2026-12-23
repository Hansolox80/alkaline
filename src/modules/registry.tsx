import {
  Activity,
  BatteryCharging,
  Bug,
  Cable,
  CircuitBoard,
  Cpu,
  FileOutput,
  Gamepad2,
  HardDrive,
  History,
  LayoutGrid,
  Microchip,
  Settings,
  Thermometer,
  Timer,
  Wifi,
  Wrench,
  type LucideIcon,
} from 'lucide-react'
import { lazy, type ComponentType, type LazyExoticComponent } from 'react'

export interface TabDef {
  /** "pilar.aba" */
  id: string
  title: string
  /** Frase curta usada na busca. */
  about: string
  icon: LucideIcon
  /** Termos alternativos para a paleta de comandos. */
  words?: string
  view: LazyExoticComponent<ComponentType>
}

export interface Pillar {
  id: string
  title: string
  icon: LucideIcon
  tabs: TabDef[]
}

export const PILLARS: Pillar[] = [
  {
    id: 'overview',
    title: 'Visão geral',
    icon: LayoutGrid,
    tabs: [
      {
        id: 'overview.panel',
        title: 'Painel',
        about: 'Saúde, temperaturas e consumo em tempo real',
        icon: LayoutGrid,
        words: 'inicio resumo dashboard auditoria saude temperatura',
        view: lazy(() => import('./overview/Panel')),
      },
      {
        id: 'overview.blackbox',
        title: 'Caixa-Preta',
        about: 'Os últimos 15 minutos antes de uma queda',
        icon: History,
        words: 'gravador crash travou reiniciou sozinho desligou historico',
        view: lazy(() => import('./blackbox/Blackbox')),
      },
    ],
  },
  {
    id: 'hw',
    title: 'Hardware & Sensores',
    icon: Cpu,
    tabs: [
      {
        id: 'hw.system',
        title: 'Sistema',
        about: 'Windows, placa-mãe, CPU, RAM, monitores e rede',
        icon: CircuitBoard,
        words: 'informacoes especificacoes bios memoria processador windows pentes modulos',
        view: lazy(() => import('./system/System')),
      },
      {
        id: 'hw.buses',
        title: 'PCIe e USB',
        about: 'Velocidade negociada de cada dispositivo',
        icon: Cable,
        words: 'barramento pistas x16 x8 porta velocidade usb 3',
        view: lazy(() => import('./system/Buses')),
      },
      {
        id: 'hw.sensors',
        title: 'Sensores',
        about: 'Todas as leituras com mínimo, máximo e gráfico',
        icon: Thermometer,
        words: 'temperatura voltagem tensao ventoinha rpm clock hwinfo',
        view: lazy(() => import('./sensors/Sensors')),
      },
      {
        id: 'hw.gpu',
        title: 'Placa de vídeo',
        about: 'Ficha técnica e leitura ao vivo da GPU',
        icon: Microchip,
        words: 'gpu nvidia amd vram driver gpu-z vbios rebar',
        view: lazy(() => import('./gpu/Gpu')),
      },
      {
        id: 'hw.disks',
        title: 'Discos',
        about: 'Saúde S.M.A.R.T., temperatura e desgaste',
        icon: HardDrive,
        words: 'ssd hd nvme smart tbw saude armazenamento',
        view: lazy(() => import('./disks/Disks')),
      },
      {
        id: 'hw.energy',
        title: 'Energia e custo',
        about: 'Consumo, conta de luz e saúde da bateria',
        icon: BatteryCharging,
        words: 'watts consumo kwh tarifa bateria luz fonte',
        view: lazy(() => import('./energy/Energy')),
      },
      {
        id: 'hw.crashes',
        title: 'Falhas',
        about: 'Telas azuis e travamentos explicados em português',
        icon: Bug,
        words: 'bsod tela azul crash whea tdr minidump evento erro desligou travou',
        view: lazy(() => import('./crashes/Crashes')),
      },
      {
        id: 'hw.latency',
        title: 'Latência',
        about: 'Drivers que causam estalos no som e engasgos',
        icon: Timer,
        words: 'dpc isr latencymon audio estalo engasgo stutter driver',
        view: lazy(() => import('./latency/Latency')),
      },
      {
        id: 'hw.export',
        title: 'Exportar',
        about: 'Relatório em HTML, JSON ou imagem',
        icon: FileOutput,
        words: 'relatorio html json png compartilhar suporte anonimo',
        view: lazy(() => import('./export/Export')),
      },
    ],
  },
  { id: 'games', title: 'Jogos & Gargalo', icon: Gamepad2, tabs: [] },
  { id: 'bench', title: 'Desempenho & Stress', icon: Activity, tabs: [] },
  { id: 'net', title: 'Rede & Periféricos', icon: Wifi, tabs: [] },
  {
    id: 'tools',
    title: 'Ferramentas & Otimização',
    icon: Wrench,
    tabs: [
      {
        id: 'tools.changes',
        title: 'Restaurar',
        about: 'Tudo que o alkaline alterou, com desfazer',
        icon: History,
        words: 'rollback desfazer reverter historico alteracoes estado original',
        view: lazy(() => import('./app/Changes')),
      },
      {
        id: 'tools.settings',
        title: 'Configurações',
        about: 'Tema, bandeja, telemetria e tarifa',
        icon: Settings,
        words: 'preferencias opcoes tema claro escuro bandeja intervalo',
        view: lazy(() => import('./app/Settings')),
      },
    ],
  },
]

export const TABS: TabDef[] = PILLARS.flatMap((p) => p.tabs)

export const findTab = (id: string): TabDef | undefined => TABS.find((t) => t.id === id)
export const pillarOf = (tabId: string): Pillar => PILLARS.find((p) => tabId.startsWith(`${p.id}.`)) ?? PILLARS[0]!
