import {
  Activity,
  ArrowDownUp,
  AudioLines,
  BatteryCharging,
  Bug,
  Cable,
  Camera,
  CircuitBoard,
  Cpu,
  FileOutput,
  Flame,
  Gamepad2,
  Gauge,
  HardDrive,
  History,
  Hourglass,
  Joystick,
  Keyboard,
  LayoutGrid,
  MemoryStick,
  Microchip,
  Monitor,
  MonitorSmartphone,
  Mouse,
  Radar,
  Settings,
  ShieldCheck,
  Thermometer,
  Timer,
  Trophy,
  Turtle,
  Users,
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
        title: 'Energia',
        about: 'Consumo, conta de luz e saúde da bateria',
        icon: BatteryCharging,
        words: 'watts consumo kwh tarifa bateria luz fonte',
        view: lazy(() => import('./energy/Energy')),
      },
      {
        id: 'hw.throttling',
        title: 'Throttling',
        about: 'Quando CPU e GPU reduzem o clock e por quê',
        icon: Turtle,
        words: 'clock baixo limite energia temperatura thermal power limit edp vrm superaquecendo lento',
        view: lazy(() => import('./throttling/Throttling')),
      },
      {
        id: 'hw.usage',
        title: 'Uso',
        about: 'Quem ocupa CPU, GPU, disco, rede, microfone e câmera',
        icon: Users,
        words: 'processos tarefas quem esta usando camera microfone gpu disco 100% memoria',
        view: lazy(() => import('./activity/Usage')),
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
  {
    id: 'bench',
    title: 'Desempenho & Stress',
    icon: Activity,
    tabs: [
      {
        id: 'bench.stress',
        title: 'Stress test',
        about: 'Carga máxima na CPU e na GPU com corte térmico',
        icon: Flame,
        words: 'estresse carga temperatura superaquecimento furmark prime95 cinebench testar',
        view: lazy(() => import('./stress/Stress')),
      },
      {
        id: 'bench.ram',
        title: 'Teste de RAM',
        about: 'Grava e confere padrões na memória, vigiando erros WHEA',
        icon: MemoryStick,
        words: 'memoria ram memtest pente modulo defeito xmp expo whea erro',
        view: lazy(() => import('./ramtest/RamTest')),
      },
      {
        id: 'bench.benchmarks',
        title: 'Benchmarks',
        about: 'CPU, GPU, física, memória, disco e IA com histórico e comparação',
        icon: Trophy,
        words: 'pontuacao score cinebench 3dmark render ssd velocidade tokens llm comparar fps cena',
        view: lazy(() => import('./bench/Benchmarks')),
      },
      {
        id: 'bench.snapshots',
        title: 'Snapshots',
        about: 'Compara temperaturas, versões e pontuações antes e depois de uma mudança',
        icon: Camera,
        words: 'comparar antes depois pasta termica driver snapshot diferenca historico',
        view: lazy(() => import('./snapshots/Snapshots')),
      },
      {
        id: 'bench.stability',
        title: 'Estabilidade',
        about: 'Confirma se overclock, undervolt ou XMP aguenta carga sem errar',
        icon: ShieldCheck,
        words: 'estavel overclock undervolt xmp expo aprovado reprovado occt',
        view: lazy(() => import('./stress/Stability')),
      },
    ],
  },
  {
    id: 'net',
    title: 'Rede & Periféricos',
    icon: Wifi,
    tabs: [
      {
        id: 'net.lag',
        title: 'Origem do lag',
        about: 'Descobre se o problema é na sua casa, no provedor ou na internet',
        icon: Radar,
        words: 'ping alto perda pacote roteador provedor internet lenta jogo travando',
        view: lazy(() => import('./network/Lag')),
      },
      {
        id: 'net.bufferbloat',
        title: 'Bufferbloat',
        about: 'Quanto a resposta piora com a internet em uso',
        icon: Gauge,
        words: 'latencia download upload qos sqm velocidade teste nota',
        view: lazy(() => import('./network/Bloat')),
      },
      {
        id: 'net.usage',
        title: 'Banda por programa',
        about: 'Quem está baixando e enviando agora',
        icon: ArrowDownUp,
        words: 'trafego consumo internet processos download upload',
        view: lazy(() => import('./network/NetUsage')),
      },
      {
        id: 'net.ping',
        title: 'Ping',
        about: 'Ping, jitter e perda contínuos para vários servidores',
        icon: Hourglass,
        words: 'latencia jitter perda sao paulo miami cloudflare google servidor',
        view: lazy(() => import('./network/Ping')),
      },
      {
        id: 'net.lan',
        title: 'Aparelhos',
        about: 'Quem está conectado à sua rede',
        icon: MonitorSmartphone,
        words: 'lan scanner ip mac wifi vizinho dispositivos conectados',
        view: lazy(() => import('./network/Lan')),
      },
      {
        id: 'net.monitor',
        title: 'Monitor',
        about: 'Taxa de atualização e testes de imagem em tela cheia',
        icon: Monitor,
        words: 'pixel morto dead pixel hz tela ghosting uniformidade hdr display vazamento luz',
        view: lazy(() => import('./peripherals/Monitor')),
      },
      {
        id: 'net.mouse',
        title: 'Mouse',
        about: 'Polling rate real e cliques duplicados',
        icon: Mouse,
        words: 'polling rate hz double click duplo clique chatter taxa dpi',
        view: lazy(() => import('./peripherals/Mouse')),
      },
      {
        id: 'net.keyboard',
        title: 'Teclado',
        about: 'Testa todas as teclas, NKRO e toques duplicados',
        icon: Keyboard,
        words: 'tecla abnt2 nkro anti-ghosting chatter falhando',
        view: lazy(() => import('./peripherals/Keyboard')),
      },
      {
        id: 'net.gamepad',
        title: 'Controle',
        about: 'Drift, círculo completo, gatilhos e vibração',
        icon: Joystick,
        words: 'gamepad joystick xbox playstation drift analogico vibracao',
        view: lazy(() => import('./peripherals/Gamepad')),
      },
      {
        id: 'net.audio',
        title: 'Áudio',
        about: 'Lados da caixa ou fone, frequências e ruído do microfone',
        icon: AudioLines,
        words: 'som microfone fone caixa estereo esquerda direita mic ruido',
        view: lazy(() => import('./peripherals/Audio')),
      },
    ],
  },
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
