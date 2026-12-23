import { AppWindow, Blend, Contrast, Grid3x3, Settings2, Sun, type LucideIcon } from 'lucide-react'
import { useState } from 'react'
import { Badge, Button, Card, KV, Note, Page, Resolve, type BadgeTone } from '@/components/ui'
import { openExternal } from '@/lib/app'
import { hertz } from '@/lib/format'
import { api, errorText, useApi } from '@/lib/ipc'
import { openLab } from '@/lib/lab'
import { toast } from '@/lib/toast'
import type { Monitor } from '@/types/ipc'

const TESTS: { icon: LucideIcon; title: string; text: string }[] = [
  { icon: Grid3x3, title: 'Pixels', text: 'Cores puras para achar pontos mortos ou presos' },
  { icon: Sun, title: 'Uniformidade', text: 'Tons de cinza que revelam vazamento de luz e manchas' },
  { icon: Blend, title: 'Degradê', text: 'Mostra se a tela exibe todos os tons, sem degraus' },
  { icon: Contrast, title: 'Contraste', text: 'Confere se detalhes escuros e claros aparecem' },
  { icon: AppWindow, title: 'Movimento', text: 'Mede a taxa real e mostra rastros (ghosting)' },
]

const HDR: Record<NonNullable<Monitor['hdr']>, { label: string; tone: BadgeTone }> = {
  on: { label: 'HDR ligado', tone: 'ok' },
  off: { label: 'HDR desligado', tone: 'neutral' },
  unsupported: { label: 'Sem HDR', tone: 'neutral' },
}

export default function MonitorPage() {
  const q = useApi('peripherals.monitors')
  return (
    <Page
      title="Monitor"
      subtitle="Taxa, resolução e testes de imagem em tela cheia"
      action={
        <Button icon={Settings2} onClick={() => void openExternal('ms-settings:display')}>
          Vídeo no Windows
        </Button>
      }
    >
      <Resolve q={q}>
        {(list) =>
          list.map((m) => <Item key={m.device} m={m} onChange={q.refresh} />)
        }
      </Resolve>
      <Card title="O que os testes mostram" subtitle="Limpe a tela e apague as luzes antes de começar">
        <ul className="grid gap-x-8 gap-y-4 sm:grid-cols-2 xl:grid-cols-5">
          {TESTS.map((t) => (
            <li key={t.title}>
              <t.icon size={18} strokeWidth={1.6} className="mb-2 text-mute" aria-hidden />
              <div className="font-medium">{t.title}</div>
              <p className="text-[13px] text-mute">{t.text}</p>
            </li>
          ))}
        </ul>
        <p className="mt-5 text-[13px] text-mute">Dentro do teste, use as setas para trocar a cor ou a velocidade, os números de 1 a 5 para trocar de teste e Esc para sair.</p>
      </Card>
    </Page>
  )
}

function Item({ m, onChange }: { m: Monitor; onChange: () => Promise<void> }) {
  const [busy, setBusy] = useState(false)
  const slow = m.current.hz + 1 < m.maxHz
  const native = m.native && (m.native[0] !== m.current.width || m.native[1] !== m.current.height)
  const fix = async () => {
    setBusy(true)
    try {
      await api('overview.fix', { target: `display:${m.device}` })
      toast.ok(`${m.name} agora está a ${m.maxHz} Hz.`)
      await onChange()
    } catch (e) {
      toast.error(errorText(e))
    } finally {
      setBusy(false)
    }
  }
  return (
    <Card
      eyebrow={m.adapter}
      title={m.name}
      action={
        <>
          {m.primary && <Badge>Principal</Badge>}
          {m.hdr && <Badge tone={HDR[m.hdr].tone}>{HDR[m.hdr].label}</Badge>}
          <Button variant="primary" onClick={() => void openLab({ view: 'monitor', device: m.device })}>
            Testar imagem
          </Button>
        </>
      }
    >
      {slow && (
        <div className="mb-4">
          <Note
            tone="warn"
            action={
              <Button size="sm" busy={busy} onClick={() => void fix()}>
                Usar {m.maxHz} Hz
              </Button>
            }
          >
            Este monitor está a {m.current.hz} Hz, mas aceita {m.maxHz} Hz nesta resolução.
          </Note>
        </div>
      )}
      <KV
        cols={2}
        rows={[
          ['Resolução', `${m.current.width} × ${m.current.height}${native ? ' (abaixo da nativa)' : ''}`],
          ['Taxa atual', hertz(m.current.hz)],
          ['Resolução nativa', m.native ? `${m.native[0]} × ${m.native[1]}` : 'Não informada'],
          ['Taxas aceitas', m.rates.length ? `${m.rates.join(', ')} Hz` : 'Não informadas'],
        ]}
      />
    </Card>
  )
}
