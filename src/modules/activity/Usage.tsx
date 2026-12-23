import { Camera, Lock, Mic } from 'lucide-react'
import { useMemo, useState } from 'react'
import { Badge, Button, Card, Empty, Loading, Meter, Note, Page, Resolve, SearchInput, Segmented } from '@/components/ui'
import { ago, dateTime, fold, mem, num, pct, plural, rate } from '@/lib/format'
import { useApp } from '@/lib/app'
import { useApi } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import { useSnapshot } from '@/lib/telemetry'
import type { ActivityStatus, AppUsage } from '@/types/ipc'

/** Já em modo completo e mesmo assim sem a velocidade por programa. */
export const NET_DENIED = 'O Windows não liberou a velocidade por programa. Feche outros programas que medem a rede e reabra esta tela. Abaixo, as conexões abertas por cada um.'

export type Resource = 'cpu' | 'memory' | 'gpu' | 'disk' | 'net'

const ENGINES: Record<string, string> = {
  '3D': 'gráficos 3D',
  VideoDecode: 'decodificação de vídeo',
  VideoEncode: 'gravação de vídeo',
  VideoProcessing: 'processamento de vídeo',
  Copy: 'cópia de memória',
  Compute: 'computação',
}
const engine = (e: string | null) => (e ? (ENGINES[e] ?? (e.startsWith('Compute') ? 'computação' : e)) : '')

interface Metric {
  value: (a: AppUsage) => number
  text: (a: AppUsage) => string
  detail: (a: AppUsage) => string
}

const METRICS: Record<Resource, Metric> = {
  cpu: { value: (a) => a.cpu, text: (a) => pct(a.cpu, a.cpu < 10 ? 1 : 0), detail: () => '' },
  memory: { value: (a) => a.memory, text: (a) => mem(a.memory), detail: () => '' },
  gpu: { value: (a) => Math.max(a.gpu, a.vram / 1e12), text: (a) => pct(a.gpu, a.gpu < 10 ? 1 : 0), detail: (a) => [a.gpu > 0.05 ? engine(a.engine) : '', a.vram > 1e6 ? `${mem(a.vram)} de VRAM` : ''].filter(Boolean).join(' · ') },
  disk: { value: (a) => a.read + a.write, text: (a) => rate(a.read + a.write), detail: (a) => `lê ${rate(a.read)} · grava ${rate(a.write)}` },
  net: {
    value: (a) => (a.down === null ? a.connections : a.down + (a.up ?? 0)),
    text: (a) => (a.down === null ? plural(a.connections, 'conexão', 'conexões') : rate(a.down + (a.up ?? 0))),
    detail: (a) => (a.down === null ? '' : `recebe ${rate(a.down)} · envia ${rate(a.up ?? 0)}${a.connections ? ` · ${plural(a.connections, 'conexão', 'conexões')}` : ''}`),
  },
}

/** Limite inferior para um programa entrar na lista de um recurso. */
const FLOOR: Record<Resource, number> = { cpu: 0.05, memory: 20e6, gpu: 1e-5, disk: 1000, net: 1 }

export function AppList({ d, by, limit = 12, query = '' }: { d: ActivityStatus; by: Resource; limit?: number; query?: string }) {
  const m = METRICS[by]
  const total = useSnapshot()?.ram.total ?? 0
  const rows = useMemo(() => {
    const f = fold(query)
    return d.apps
      .filter((a) => m.value(a) > FLOOR[by] && (!f || fold(`${a.name} ${a.title ?? ''}`).includes(f)))
      .sort((a, b) => m.value(b) - m.value(a))
      .slice(0, limit)
  }, [d, m, by, limit, query])
  const top = by === 'cpu' || by === 'gpu' ? 100 : by === 'memory' ? total : (rows[0] && m.value(rows[0])) || 1
  if (!d.ready && by !== 'memory') return <Loading text="Medindo por um segundo" />
  if (!rows.length) return <Empty title="Nenhum programa usando agora" />
  return (
    <ul className="flex flex-col">
      {rows.map((a) => (
        <li key={a.name} className="grid grid-cols-[minmax(0,1fr)_minmax(80px,220px)_110px] items-center gap-5 border-b border-line-soft py-2.5 last:border-0">
          <div className="min-w-0">
            <div className="flex items-center gap-2">
              <span className="truncate font-medium">{a.title ?? a.name}</span>
              {a.system && <Badge tip="Processo do próprio Windows. Não deve ser encerrado.">Windows</Badge>}
            </div>
            <div className="num truncate text-[12.5px] text-mute">
              {[a.title ? a.name : null, a.pids.length > 1 ? `${num(a.pids.length)} processos` : null, m.detail(a)].filter(Boolean).join(' · ')}
            </div>
          </div>
          <Meter value={m.value(a)} max={top} label={a.name} />
          <span className="num text-right font-medium">{m.text(a)}</span>
        </li>
      ))}
    </ul>
  )
}

const OPTIONS = [
  { value: 'cpu', label: 'Processador' },
  { value: 'memory', label: 'Memória' },
  { value: 'gpu', label: 'GPU' },
  { value: 'disk', label: 'Disco' },
  { value: 'net', label: 'Rede' },
] as const satisfies { value: Resource; label: string }[]

/** Aviso do que falta sem o modo completo. `denied` é o texto de quem já é Admin e mesmo assim não recebeu a medição. */
export function AdminNote({ children, denied }: { children: string; denied: string }) {
  if (useApp()?.elevated) return <Note tone="warn">{denied}</Note>
  return (
    <Note
      icon={Lock}
      action={
        <Button size="sm" onClick={() => void elevate()}>
          Reiniciar como Admin
        </Button>
      }
    >
      {children}
    </Note>
  )
}

export default function Usage() {
  const q = useApi('activity.status', undefined, { every: 1500 })
  const [by, setBy] = useState<Resource>('cpu')
  const [text, setText] = useState('')
  const [all, setAll] = useState(false)
  return (
    <Page title="Quem está usando" subtitle="Programas que mais ocupam cada parte do PC, atualizado ao vivo">
      <Card
        action={<SearchInput value={text} onChange={setText} placeholder="Filtrar programa" className="w-56" />}
        title={<Segmented label="Recurso" options={OPTIONS} value={by} onChange={setBy} />}
      >
        <Resolve q={q} loading="Medindo o uso">
          {(d) => (
            <>
              {d.ready && by === 'disk' && !d.diskExact && (
                <div className="mb-2">
                  <AdminNote denied="O Windows não informou o uso exato do disco: os números incluem rede e outros dispositivos.">Sem o modo completo, os números incluem rede e outros dispositivos, não só o disco.</AdminNote>
                </div>
              )}
              {d.ready && by === 'net' && d.apps.every((a) => a.down === null) && (
                <div className="mb-2">
                  <AdminNote denied={NET_DENIED}>A velocidade por programa exige o modo completo. Abaixo, as conexões abertas por cada um.</AdminNote>
                </div>
              )}
              <AppList d={d} by={by} limit={all ? 200 : 12} query={text} />
              <Button size="sm" variant="ghost" className="mt-2 self-start" onClick={() => setAll((v) => !v)}>
                {all ? 'Mostrar só os 12 maiores' : 'Mostrar todos'}
              </Button>
            </>
          )}
        </Resolve>
      </Card>
      <Privacy d={q.data} />
    </Page>
  )
}

function Privacy({ d }: { d: ActivityStatus | undefined }) {
  return (
    <Card title="Microfone e câmera" subtitle="Quem está usando agora e quem usou por último, segundo o Windows">
      {!d ? (
        <Loading />
      ) : (
        <div className="grid gap-x-10 gap-y-5 lg:grid-cols-2">
          {(['microphone', 'webcam'] as const).map((dev) => {
            const list = d.privacy.filter((p) => p.device === dev).slice(0, 6)
            const Icon = dev === 'microphone' ? Mic : Camera
            return (
              <div key={dev}>
                <h3 className="mb-1 flex items-center gap-2 text-[13px] font-medium">
                  <Icon size={15} strokeWidth={1.8} aria-hidden /> {dev === 'microphone' ? 'Microfone' : 'Câmera'}
                </h3>
                {list.length === 0 ? (
                  <p className="py-2 text-[13px] text-mute">Nenhum programa usou.</p>
                ) : (
                  <ul>
                    {list.map((p) => (
                      <li key={`${p.app}${p.started}`} className="flex items-center justify-between gap-4 border-b border-line-soft py-2 last:border-0">
                        <span className="min-w-0 truncate">{p.app}</span>
                        {p.inUse ? (
                          <Badge tone="warn">Em uso agora</Badge>
                        ) : (
                          <span className="num shrink-0 text-[13px] text-mute" data-tip={dateTime(p.stopped ?? p.started)}>
                            {ago(p.stopped ?? p.started)}
                          </span>
                        )}
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            )
          })}
        </div>
      )}
    </Card>
  )
}
