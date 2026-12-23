import { Play, Square, Trash2 } from 'lucide-react'
import { useEffect } from 'react'
import { ask, Badge, Button, Card, Empty, Meter, Page, Resolve, Segmented, SettingRow, Stat, Table, Td, Term, Th, Toggle, Tr } from '@/components/ui'
import { clock, dateTime, num, temp, timer } from '@/lib/format'
import { api, errorText, useApi } from '@/lib/ipc'
import { persisted, useStore } from '@/lib/store'
import { toast } from '@/lib/toast'
import type { StressEntry } from '@/types/ipc'
import { EndCard, LimitFields, LiveParts, OutcomeIcon, prefs, useStress } from './shared'

const MINUTES = [1, 5, 10, 30]
const choice = persisted('stability', { minutes: 5, cpu: true, gpu: true })

export default function StabilityPage() {
  const { data: s, running, busy, begin, stop } = useStress()
  const p = useStore(prefs)
  const c = useStore(choice)
  const history = useApi('stress.history')
  const { refresh } = history
  useEffect(() => {
    if (!running) void refresh()
  }, [running, refresh])

  const clear = async () => {
    if (!(await ask({ title: 'Apagar o histórico de testes?', body: 'Os resultados anteriores não podem ser recuperados.', confirm: 'Apagar', danger: true }))) return
    try {
      await api('stress.clearHistory')
      await refresh()
    } catch (e) {
      toast.error(errorText(e))
    }
  }

  return (
    <Page
      title="Verificador de estabilidade"
      subtitle="Confirma se um overclock, undervolt ou perfil XMP aguenta carga sem errar"
      action={
        running ? (
          <Button variant="danger" icon={Square} onClick={() => void stop()}>
            Parar
          </Button>
        ) : (
          <Button
            variant="primary"
            icon={Play}
            busy={busy}
            disabled={!c.cpu && !c.gpu}
            onClick={() => void begin({ cpu: c.cpu, gpu: c.gpu, kind: 'mixed', threads: 0, seconds: c.minutes * 60, cpuLimit: p.cpuLimit, gpuLimit: p.gpuLimit })}
          >
            Verificar por {num(c.minutes)} min
          </Button>
        )
      }
    >
      {running && s ? (
        <Card>
          <div className="grid items-center gap-x-8 gap-y-4 xl:grid-cols-[auto_1fr_auto_auto_auto]">
            <Stat size="lg" label={s.starting ? 'Preparando' : 'Restante'} value={s.seconds ? timer(s.seconds - s.elapsed) : timer(s.elapsed)} />
            <Meter label="Progresso" value={s.seconds ? s.elapsed : null} max={s.seconds || 1} />
            <Stat label="Contas da CPU" value={s.cpu ? num(s.cpu.checks) : '—'} hint={s.cpu ? (s.cpu.errors ? `${num(s.cpu.errors)} erradas` : 'todas certas') : 'fora do teste'} tone={s.cpu?.errors ? 'crit' : 'neutral'} />
            <Stat label="Contas da GPU" value={s.gpu ? num(s.gpu.checks) : '—'} hint={s.gpu ? (s.gpu.artifacts ? `${num(s.gpu.artifacts)} erradas` : 'todas certas') : 'fora do teste'} tone={s.gpu?.artifacts ? 'crit' : 'neutral'} />
            <Stat label={<Term k="WHEA">Erros de hardware</Term>} value={num(s.events.length)} hint="registrados pelo Windows" tone={s.events.length ? 'crit' : 'neutral'} />
          </div>
        </Card>
      ) : (
        <Card title="Como verificar">
          <SettingRow title="Duração" hint="Use 1 minuto entre um ajuste e outro e 30 minutos para a confirmação final.">
            <Segmented label="Duração" options={MINUTES.map((m) => ({ value: m, label: `${m} min` }))} value={c.minutes} onChange={(minutes) => choice.set((v) => ({ ...v, minutes }))} />
          </SettingRow>
          <SettingRow title="CPU e memória" hint="Carga mista com todas as contas conferidas em cada núcleo.">
            <Toggle label="Verificar CPU e memória" checked={c.cpu} onChange={(cpu) => choice.set((v) => ({ ...v, cpu }))} />
          </SettingRow>
          <SettingRow title="GPU" hint="Cena 3D pesada com contas conferidas a cada segundo.">
            <Toggle label="Verificar GPU" checked={c.gpu} onChange={(gpu) => choice.set((v) => ({ ...v, gpu }))} />
          </SettingRow>
          <LimitFields disabled={running} />
        </Card>
      )}
      {!running && s?.end && <EndCard end={s.end} s={s} />}
      {running && <LiveParts s={s} running />}
      <Card
        title="Registro"
        action={
          history.data?.length ? (
            <Button size="sm" variant="ghost" icon={Trash2} onClick={() => void clear()}>
              Apagar
            </Button>
          ) : null
        }
      >
        <Resolve q={history}>{(h) => <Log entries={h} />}</Resolve>
      </Card>
    </Page>
  )
}

function Log({ entries }: { entries: StressEntry[] }) {
  if (!entries.length) return <Empty title="Nenhum teste registrado">Cada teste terminado aparece aqui com o resultado, inclusive os da tela Stress test.</Empty>
  return (
    <Table className="max-h-[440px]">
      <thead>
        <tr>
          <Th>Resultado</Th>
          <Th>Quando</Th>
          <Th>Testado</Th>
          <Th right>Duração</Th>
          <Th right>CPU máx.</Th>
          <Th right>GPU máx.</Th>
          <Th right>Clock mín. da CPU</Th>
        </tr>
      </thead>
      <tbody>
        {entries.map((e) => (
          <Tr key={e.ts}>
            <Td>
              <span className="flex items-center gap-2.5" data-tip={e.end.text}>
                <OutcomeIcon outcome={e.end.outcome} size={16} />
                {e.end.title}
              </span>
            </Td>
            <Td className="num whitespace-nowrap text-mute">{dateTime(e.ts)}</Td>
            <Td>
              <span className="flex gap-1.5">
                {e.cpu && <Badge>CPU</Badge>}
                {e.gpu && <Badge>GPU</Badge>}
              </span>
            </Td>
            <Td right>
              {timer(e.elapsed)}
              {e.planned > 0 && <span className="text-mute"> / {timer(e.planned)}</span>}
            </Td>
            <Td right>{e.peak.cpuTemp === null ? '—' : temp(e.peak.cpuTemp)}</Td>
            <Td right>{e.peak.gpuTemp === null ? '—' : temp(e.peak.gpuTemp)}</Td>
            <Td right>{e.peak.cpuMhzMin === null ? '—' : clock(e.peak.cpuMhzMin)}</Td>
          </Tr>
        ))}
      </tbody>
    </Table>
  )
}
