import { Leaf, TriangleAlert } from 'lucide-react'
import { useState } from 'react'
import { Button, Card, cn, KV, Note, Page, Resolve, SensorText } from '@/components/ui'
import { fail } from '@/lib/fail'
import { clock, dateTime, temp, watts } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { elevate } from '@/lib/nav'
import { primaryGpu, useSnapshot } from '@/lib/telemetry'
import type { EcoLevel, EcoStatus } from '@/types/ipc'

const LEVELS: Record<EcoLevel, { label: string; about: string }> = {
  light: { label: 'Leve', about: 'Desliga o turbo da CPU. Bom para jogar com menos calor.' },
  quiet: { label: 'Silencioso', about: 'Para filmes, trabalho e jogos leves à noite.' },
  minimum: { label: 'Mínimo', about: 'O menor consumo. Jogos pesados ficam lentos.' },
}

export default function EcoPage() {
  const q = useApi('eco.status', undefined, { every: 3000 })
  return (
    <Page title="Modo Eco" subtitle="Um clique para um PC frio e silencioso. Desligar devolve tudo como estava.">
      <Resolve q={q}>{(d) => <Body d={d} refresh={q.refresh} />}</Resolve>
    </Page>
  )
}

function Body({ d, refresh }: { d: EcoStatus; refresh: () => Promise<void> }) {
  const [busy, setBusy] = useState(false)
  const snap = useSnapshot()
  const gpu = primaryGpu(snap)
  const set = async (on: boolean, level: EcoLevel) => {
    setBusy(true)
    try {
      await api('eco.set', { on, level })
    } catch (e) {
      fail(e)
    }
    await refresh()
    setBusy(false)
  }
  const cpu = d.cpu && (d.cpu[0] === d.cpu[1] ? `${d.cpu[0]}%` : `${d.cpu[0]}% na tomada, ${d.cpu[1]}% na bateria`)
  return (
    <>
      <Card>
        <div className="flex flex-wrap items-center gap-6">
          <span className={cn('grid size-14 shrink-0 place-items-center rounded-2xl border border-line', d.on ? 'bg-pill text-ok' : 'bg-track text-mute')}>
            <Leaf size={26} strokeWidth={1.6} aria-hidden />
          </span>
          <div className="min-w-0 flex-1">
            <div className="text-[20px] leading-7 font-semibold">{d.on ? 'Modo Eco ligado' : 'Modo Eco desligado'}</div>
            <p className="num text-[13px] text-mute">{d.on && d.since ? `Desde ${dateTime(d.since)}. Você também pode desligar pelo ícone na bandeja.` : 'Escolha um nível e ligue. O atalho também fica no menu do ícone da bandeja.'}</p>
          </div>
          <Button variant={d.on ? 'secondary' : 'primary'} busy={busy} onClick={() => void set(!d.on, d.level)}>
            {d.on ? 'Desligar' : 'Ligar agora'}
          </Button>
        </div>
      </Card>

      <div role="radiogroup" aria-label="Nível do Modo Eco" className="grid gap-4 md:grid-cols-3">
        {d.levels.map((l) => {
          const on = l.level === d.level
          return (
            <button
              key={l.level}
              type="button"
              role="radio"
              aria-checked={on}
              disabled={busy}
              onClick={() => !on && void set(d.on, l.level)}
              className={cn('card-surface p-5 text-left disabled:opacity-60', on ? 'border-line-strong ring-1 ring-fill' : 'hover:border-line-strong')}
            >
              <div className="text-[15px] font-semibold">{LEVELS[l.level].label}</div>
              <p className="mt-1 min-h-10 text-[13px] text-mute">{LEVELS[l.level].about}</p>
              <dl className="num mt-3 flex gap-6 text-[13px]">
                <div>
                  <dt className="text-mute">CPU até</dt>
                  <dd className="text-[17px] font-semibold">{l.cpuPercent}%</dd>
                </div>
                <div>
                  <dt className="text-mute">GPU até</dt>
                  <dd className="text-[17px] font-semibold">{l.gpuPercent}%</dd>
                </div>
              </dl>
              {!d.on && d.cpu && d.cpu[0] <= l.cpuPercent && <p className="num mt-2 text-[12.5px] text-mute">O plano atual já limita a CPU a {d.cpu[0]}% na tomada.</p>}
            </button>
          )
        })}
      </div>

      {d.otherPlan && (
        <Note
          tone="warn"
          icon={TriangleAlert}
          action={
            <Button size="sm" onClick={() => void set(true, d.level)}>
              Aplicar neste plano
            </Button>
          }
        >
          O plano de energia do Windows mudou depois que o modo foi ligado, e o limite da CPU ficou no plano anterior.
        </Note>
      )}
      {d.gpuError && (
        <Note tone="warn" icon={TriangleAlert}>
          {d.gpuError} O limite da CPU continua valendo.
        </Note>
      )}
      {d.gpuNeedsAdmin && (
        <Note
          action={
            <Button size="sm" onClick={() => void elevate()}>
              Reiniciar como Admin
            </Button>
          }
        >
          Sem o modo completo, só a CPU é limitada. A placa de vídeo entra quando o alkaline abre como Administrador.
        </Note>
      )}

      <Card title="Em vigor agora">
        <KV
          rows={[
            ['Estado máximo do processador', cpu ?? 'O Windows não informou'],
            ...(d.gpus.length ? d.gpus.map((g): [string, string] => [g.name, `Até ${g.value}`]) : [['Placa de vídeo', 'Sem limite do Modo Eco'] as [string, string]]),
            ['Clock da CPU', <SensorText key="c" value={snap?.cpu.clockMhz} format={clock} />],
            ['Temperatura da CPU', <SensorText key="t" value={snap?.cpu.temp} format={temp} />],
            ['Consumo da placa de vídeo', <SensorText key="g" value={gpu?.powerW} format={watts} />],
          ]}
        />
        <p className="mt-4 text-[13px] text-mute">Os valores originais ficam guardados antes de cada mudança. O modo nunca aumenta um limite que você já tinha deixado menor.</p>
      </Card>
    </>
  )
}
