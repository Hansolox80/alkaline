import { ArrowRight, Check, ExternalLink, Lock, Minus, RotateCw, TriangleAlert } from 'lucide-react'
import { useState } from 'react'
import { ask, Badge, Button, Card, cn, KV, Note, Page, Resolve } from '@/components/ui'
import { openExternal, useApp } from '@/lib/app'
import { fail } from '@/lib/fail'
import { isoDate } from '@/lib/format'
import { api, useApi } from '@/lib/ipc'
import { elevate, go, intentStore } from '@/lib/nav'
import type { BiosInfo } from '@/types/ipc'
import { isRaptorDesktop, topics, type Topic, type TopicId } from './guide'

export default function BiosPage() {
  const q = useApi('bios.info')
  return (
    <Page title="Guia de BIOS" subtitle="O que vale a pena ajustar na placa-mãe, passo a passo, com o que já está ativo no seu PC" action={q.data && <Restart d={q.data} />}>
      <Resolve q={q}>{(d) => <Body d={d} />}</Resolve>
    </Page>
  )
}

function Restart({ d }: { d: BiosInfo }) {
  const elevated = useApp()?.elevated ?? false
  const [busy, setBusy] = useState(false)
  if (d.uefi === false) return null
  const run = async () => {
    if (!elevated) return elevate()
    const ok = await ask({
      title: 'Reiniciar o PC direto na BIOS?',
      body: 'O computador reinicia em 3 segundos e abre a tela de configuração da placa-mãe. Salve seus trabalhos antes.',
      confirm: 'Reiniciar agora',
      danger: true,
    })
    if (!ok) return
    setBusy(true)
    await api('bios.restart').catch(fail)
    setBusy(false)
  }
  return (
    <Button icon={elevated ? RotateCw : Lock} busy={busy} tip={elevated ? undefined : 'Exige o modo completo. Clique para reabrir como Administrador.'} onClick={() => void run()}>
      Reiniciar direto na BIOS
    </Button>
  )
}

/** O que o PC informa sobre cada assunto: `true` já está certo. */
function state(id: TopicId, d: BiosInfo): { on: boolean | null; text: string } | null {
  if (id === 'xmp' && d.ram) return { on: d.ram.current >= d.ram.rated, text: `${d.ram.current} de ${d.ram.rated} MT/s` }
  if (id === 'rebar' && d.rebar.length) {
    const known = d.rebar.filter((r) => r.on !== null)
    if (!known.length) return { on: null, text: 'O Windows não informou' }
    const on = known.every((r) => r.on)
    return { on, text: on ? 'Ativo' : 'Desativado' }
  }
  return null
}

function Body({ d }: { d: BiosInfo }) {
  const list = topics(d)
  const [open, setOpen] = useState<TopicId>(() => {
    const asked = intentStore.get()
    intentStore.set(null)
    return list.find((t) => t.id === asked)?.id ?? list.find((t) => state(t.id, d)?.on === false)?.id ?? 'before'
  })
  const topic = list.find((t) => t.id === open)!
  return (
    <>
      <Card title="Seu PC">
        <KV
          cols={2}
          rows={[
            [d.notebook ? 'Modelo' : 'Placa-mãe', d.notebook ? (d.system ?? d.board) : (d.board ?? d.system)],
            ['Tecla para entrar', d.key ? <Key key="k" d={d} /> : 'Consulte o manual da placa-mãe'],
            ['Versão da BIOS', [d.version, d.date && isoDate(d.date)].filter(Boolean).join(', de ')],
            ['Processador', d.cpu],
            ['Modo de partida', d.uefi === null ? null : d.uefi ? 'UEFI' : 'Legado (CSM)'],
            ['Secure Boot', d.secureBoot === null ? null : d.secureBoot ? 'Ativo' : 'Desativado'],
          ]}
        />
      </Card>
      {isRaptorDesktop(d) && (
        <Note
          tone="warn"
          icon={TriangleAlert}
          action={
            <Button size="sm" icon={ExternalLink} onClick={() => void openExternal('https://community.intel.com/t5/Processors/Intel-Core-13th-and-14th-Gen-Vmin-Shift-Instabilty-Update-New/m-p/1686948')}>
              Aviso da Intel
            </Button>
          }
        >
          Processadores Intel de 13ª e 14ª geração para PCs de mesa podem perder estabilidade com BIOS antiga. Instale a BIOS mais nova do fabricante (microcódigo 0x12F ou posterior) e use o perfil Intel Default Settings.
          {d.microcode && ` O seu está no microcódigo ${d.microcode}.`}
        </Note>
      )}
      <div className="grid items-start gap-5 lg:grid-cols-[260px_minmax(0,1fr)]">
        <nav aria-label="Assuntos" className="card-surface flex flex-col p-2">
          {list.map((t) => {
            const s = state(t.id, d)
            return (
              <button
                key={t.id}
                type="button"
                aria-current={t.id === open}
                onClick={() => setOpen(t.id)}
                className={cn('flex items-center gap-3 rounded-lg px-3 py-2.5 text-left', t.id === open ? 'bg-pill' : 'hover:bg-pill-hover')}
              >
                <span className="min-w-0 flex-1">
                  <span className="block font-medium">{t.title}</span>
                  {s && <span className="num block text-[12.5px] text-mute">{s.text}</span>}
                </span>
                {s && s.on !== null && (s.on ? <Check size={15} className="shrink-0 text-ok-2" aria-label="Certo" /> : <Minus size={15} className="shrink-0 text-warn" aria-label="Pode melhorar" />)}
              </button>
            )
          })}
        </nav>
        <Article key={topic.id} t={topic} s={state(topic.id, d)} />
      </div>
    </>
  )
}

function Key({ d }: { d: BiosInfo }) {
  return (
    <span className="inline-flex items-center gap-2">
      {d.key!.how && <span className="text-mute">{d.key!.how}</span>}
      <kbd className="rounded-md border border-line-strong bg-track px-2 py-0.5 font-sans text-[12.5px] font-medium">{d.key!.key}</kbd>
    </span>
  )
}

function Article({ t, s }: { t: Topic; s: ReturnType<typeof state> }) {
  return (
    <Card title={t.title} action={s && s.on !== null && <Badge tone={s.on ? 'ok' : 'warn'}>{s.text}</Badge>}>
      <div className="flex max-w-[72ch] flex-col gap-5">
        <p>{t.what}</p>
        <p className="text-mute">{t.gain}</p>
        <section>
          <h3 className="mb-2 font-medium">Passo a passo</h3>
          <ol className="flex flex-col gap-2.5">
            {t.steps.map((x, i) => (
              <li key={x} className="flex gap-3">
                <span className="num grid size-6 shrink-0 place-items-center rounded-full border border-line bg-track text-[12px] text-mute">{i + 1}</span>
                <span>{x}</span>
              </li>
            ))}
          </ol>
        </section>
        <section>
          <h3 className="mb-2 font-medium">Cuidados</h3>
          <ul className="flex flex-col gap-2 text-mute">
            {t.care.map((x) => (
              <li key={x} className="flex gap-3">
                <span className="mt-[9px] size-1 shrink-0 rounded-full bg-fill" aria-hidden />
                <span>{x}</span>
              </li>
            ))}
          </ul>
        </section>
        {(t.check || t.links) && (
          <div className="flex flex-wrap items-center gap-3 border-t border-line-soft pt-4">
            {t.check && (
              <>
                <span className="mr-auto text-[13px] text-mute">{t.check.text}</span>
                <Button size="sm" icon={ArrowRight} onClick={() => go(t.check!.tab)}>
                  {t.check.label}
                </Button>
              </>
            )}
            {t.links?.map((l) => (
              <Button key={l.url} size="sm" icon={ExternalLink} onClick={() => void openExternal(l.url)}>
                {l.label}
              </Button>
            ))}
          </div>
        )}
      </div>
    </Card>
  )
}
