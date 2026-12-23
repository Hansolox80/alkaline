import { Laptop, MonitorSmartphone, Play, Router, Square } from 'lucide-react'
import { useMemo, useState } from 'react'
import { Badge, Button, Card, Empty, Meter, Note, Page, Resolve, SearchInput, Table, Td, Th, Tr } from '@/components/ui'
import { fold, plural } from '@/lib/format'
import { useJob } from '@/lib/job'
import type { ScanStatus } from '@/types/ipc'

const ROLE = {
  this: { icon: Laptop, label: 'Este PC' },
  router: { icon: Router, label: 'Roteador' },
  device: { icon: MonitorSmartphone, label: '' },
} as const

export default function Lan() {
  const job = useJob('network.scanStatus', 'network.scanStart', 'network.scanStop', 400)
  return (
    <Page
      title="Aparelhos na rede"
      subtitle="Lista quem está conectado à mesma rede que este PC"
      action={
        job.running ? (
          <Button icon={Square} onClick={() => void job.stop()}>
            Parar
          </Button>
        ) : (
          <Button variant="primary" icon={Play} busy={job.busy} onClick={() => void job.start()}>
            {job.data?.hosts.length ? 'Procurar de novo' : 'Procurar aparelhos'}
          </Button>
        )
      }
    >
      <Resolve q={job}>{(d) => <View d={d} />}</Resolve>
    </Page>
  )
}

function View({ d }: { d: ScanStatus }) {
  const [text, setText] = useState('')
  const rows = useMemo(() => {
    const f = fold(text)
    return d.hosts.filter((h) => !f || fold(`${h.ip} ${h.name ?? ''} ${h.mac ?? ''}`).includes(f))
  }, [d.hosts, text])
  if (!d.running && !d.hosts.length) {
    return (
      <Card>
        <Empty icon={MonitorSmartphone} title={d.error ?? 'Nenhuma busca feita ainda'}>
          A busca acontece só dentro da sua rede. Nada é enviado para a internet.
        </Empty>
      </Card>
    )
  }
  return (
    <>
      {d.running && (
        <Card title={d.range ? `Procurando em ${d.range}` : 'Procurando'}>
          <Meter value={d.progress * 100} label="Progresso da busca" />
        </Card>
      )}
      {d.error && <Note tone="warn">{d.error}</Note>}
      <Card
        title={plural(d.hosts.length, 'aparelho encontrado', 'aparelhos encontrados')}
        subtitle={d.running ? undefined : `Rede ${d.range ?? ''}`}
        action={<SearchInput value={text} onChange={setText} placeholder="Filtrar" className="w-52" />}
      >
        <Table>
          <thead>
            <tr>
              <Th>Aparelho</Th>
              <Th>Endereço IP</Th>
              <Th>Endereço MAC</Th>
              <Th />
            </tr>
          </thead>
          <tbody>
            {rows.map((h) => {
              const r = ROLE[h.role]
              return (
                <Tr key={h.ip}>
                  <Td>
                    <span className="flex items-center gap-3">
                      <r.icon size={16} strokeWidth={1.6} className="shrink-0 text-mute" aria-hidden />
                      <span className={h.name ? 'selectable font-medium' : 'text-mute'}>{h.name ?? 'Sem nome'}</span>
                    </span>
                  </Td>
                  <Td className="num selectable">{h.ip}</Td>
                  <Td className="num selectable">
                    {h.mac ?? <span className="text-mute">Não informado</span>}
                    {h.random && (
                      <span className="ml-2 text-[12px] text-mute" data-tip="Celulares e notebooks modernos usam um endereço MAC aleatório por rede, por privacidade.">
                        aleatório
                      </span>
                    )}
                  </Td>
                  <Td right>{r.label && <Badge>{r.label}</Badge>}</Td>
                </Tr>
              )
            })}
          </tbody>
        </Table>
        {!d.running && <p className="mt-3 text-[13px] text-mute">Se não reconhecer um aparelho, troque a senha do Wi-Fi. Aparelhos em economia de energia podem não aparecer.</p>}
      </Card>
    </>
  )
}
