import { ChevronDown, Copy, FileSearch, Lock, ShieldCheck } from 'lucide-react'
import { useMemo, useState } from 'react'
import { Badge, Button, Card, Empty, KV, Note, Page, Resolve, Segmented, SeverityIcon, Table, Td, Term, Th, Tr, cn } from '@/components/ui'
import { ago, dateTime, num, plural } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import { elevate, go } from '@/lib/nav'
import { toast } from '@/lib/toast'
import type { AppCrash, CrashItem, CrashReport } from '@/types/ipc'

const KINDS: Record<CrashItem['kind'], string> = {
  bugcheck: 'Telas azuis',
  power: 'Desligamentos',
  whea: 'Hardware',
  video: 'Vídeo',
}
const ORDER = ['bugcheck', 'power', 'whea', 'video'] as const

export default function Crashes() {
  const q = useApi('crashes.list')
  return (
    <Page title="Falhas" subtitle="Telas azuis, desligamentos e travamentos registrados pelo Windows, explicados em português">
      <Resolve q={q} loading="Lendo os registros do Windows">
        {(d) => <Report d={d} />}
      </Resolve>
    </Page>
  )
}

function Report({ d }: { d: CrashReport }) {
  const [kind, setKind] = useState<CrashItem['kind'] | 'all'>('all')
  const [open, setOpen] = useState<string | null>(d.items[0]?.id ?? null)
  const count = useMemo(() => Object.fromEntries(ORDER.map((k) => [k, d.items.filter((i) => i.kind === k).length])) as Record<CrashItem['kind'], number>, [d])
  const shown = kind === 'all' ? d.items : d.items.filter((i) => i.kind === kind)
  return (
    <>
      {d.dumps === 'requires_admin' && (
        <Note
          icon={Lock}
          action={
            <Button size="sm" onClick={() => void elevate()}>
              Reiniciar como Admin
            </Button>
          }
        >
          O Windows só deixa o Administrador ler os arquivos de despejo, que mostram o driver envolvido em cada tela azul.
        </Note>
      )}
      <Card
        title={`Últimos ${d.days} dias`}
        subtitle={d.items.length ? plural(d.items.length, 'ocorrência', 'ocorrências') : undefined}
        action={
          d.items.length > 0 && (
            <Segmented
              label="Tipo de falha"
              value={kind}
              onChange={setKind}
              options={[
                { value: 'all' as const, label: 'Tudo' },
                ...ORDER.map((k) => ({ value: k, label: `${KINDS[k]} ${num(count[k])}`, disabled: count[k] === 0 })),
              ]}
            />
          )
        }
      >
        {d.items.length === 0 ? (
          <Empty icon={ShieldCheck} title="Nenhuma falha grave">
            O Windows não registrou tela azul, queda de energia, erro de hardware nem travamento de vídeo neste período.
          </Empty>
        ) : (
          <ul className="flex flex-col">
            {shown.map((i) => (
              <Item key={i.id} i={i} open={open === i.id} onToggle={() => setOpen(open === i.id ? null : i.id)} />
            ))}
          </ul>
        )}
      </Card>
      <Apps apps={d.apps} />
    </>
  )
}

function asText(i: CrashItem): string {
  return [
    `${i.title} (${dateTime(i.ts)})`,
    [i.code, i.name].filter(Boolean).join(' '),
    i.driver && `Driver: ${i.driver}`,
    i.stack.length > 0 && `Drivers na pilha: ${i.stack.join(', ')}`,
    ...i.details.map(([k, v]) => `${k}: ${v}`),
  ]
    .filter(Boolean)
    .join('\n')
}

function Item({ i, open, onToggle }: { i: CrashItem; open: boolean; onToggle: () => void }) {
  const copy = () =>
    navigator.clipboard.writeText(asText(i)).then(
      () => toast.ok('Detalhes copiados'),
      () => toast.error('Não foi possível copiar'),
    )
  return (
    <li className="border-b border-line-soft last:border-0">
      <button type="button" aria-expanded={open} onClick={onToggle} className="flex w-full items-center gap-3 py-3 text-left">
        <SeverityIcon severity={i.severity} size={17} />
        <span className="min-w-0 flex-1">
          <span className="block truncate font-medium">{i.title}</span>
          <span className="num block truncate text-[12.5px] text-mute">
            {[i.code, i.name, i.driver].filter(Boolean).join(' · ')}
          </span>
        </span>
        {i.count > 1 && <Badge>{plural(i.count, 'registro', 'registros')}</Badge>}
        <span className="num shrink-0 text-right text-[13px] text-mute">
          {dateTime(i.ts)}
          <span className="block text-[12px]">{ago(i.ts)}</span>
        </span>
        <ChevronDown size={16} className={cn('shrink-0 text-mute transition-transform', open && 'rotate-180')} aria-hidden />
      </button>
      {open && (
        <div className="animate-enter pb-5 pl-8">
          <p className="selectable max-w-3xl text-mute">{i.what}</p>
          <div className="mt-4 grid gap-x-10 gap-y-4 lg:grid-cols-2">
            <List title="Causas comuns" items={i.causes} />
            <List title="O que fazer" items={i.steps} ordered />
          </div>
          {(i.stack.length > 0 || i.details.length > 0) && (
            <div className="mt-4 max-w-3xl">
              <KV
                rows={[
                  i.stack.length > 0 && ['Drivers de terceiros na pilha', i.stack.join(', ')],
                  ...i.details.map(([k, v]): [string, string] => [k, v]),
                ]}
              />
            </div>
          )}
          <div className="mt-4 flex gap-2">
            <Button size="sm" icon={Copy} onClick={() => void copy()}>
              Copiar detalhes
            </Button>
            {i.kind === 'power' && (
              <Button size="sm" onClick={() => go('overview.blackbox')}>
                Ver a Caixa-Preta
              </Button>
            )}
          </div>
        </div>
      )}
    </li>
  )
}

function List({ title, items, ordered }: { title: string; items: string[]; ordered?: boolean }) {
  const L = ordered ? 'ol' : 'ul'
  return (
    <div>
      <h3 className="mb-1.5 text-[13px] font-medium">{title}</h3>
      <L className={cn('selectable flex flex-col gap-1 pl-4 text-[13.5px] text-mute', ordered ? 'list-decimal' : 'list-disc')}>
        {items.map((t) => (
          <li key={t}>{t}</li>
        ))}
      </L>
    </div>
  )
}

function Apps({ apps }: { apps: AppCrash[] }) {
  const [all, setAll] = useState(false)
  const shown = all ? apps : apps.slice(0, 8)
  return (
    <Card title="Programas que fecharam sozinhos" subtitle={apps.length ? 'Agrupados por programa e causa' : undefined}>
      {apps.length === 0 ? (
        <Empty icon={FileSearch} title="Nenhum programa travou neste período" />
      ) : (
        <>
          <Table>
            <thead>
              <tr>
                <Th>Programa</Th>
                <Th>O que houve</Th>
                <Th>Módulo</Th>
                <Th right>Vezes</Th>
                <Th right>Última vez</Th>
              </tr>
            </thead>
            <tbody>
              {shown.map((a) => (
                <Tr key={`${a.app}${a.module}${a.code}${a.hang}`}>
                  <Td className="selectable font-medium">{a.app}</Td>
                  <Td>
                    {a.what}
                    {a.hint && <span className="block text-[12.5px] text-mute">{a.hint}</span>}
                  </Td>
                  <Td className="selectable text-mute">
                    {a.module ?? '—'}
                    {a.code && <span className="num block text-[12px]">{a.code}</span>}
                  </Td>
                  <Td right>{num(a.count)}</Td>
                  <Td right className="whitespace-nowrap text-mute">
                    {dateTime(a.last)}
                  </Td>
                </Tr>
              ))}
            </tbody>
          </Table>
          {apps.length > shown.length && (
            <div className="mt-3">
              <Button size="sm" variant="ghost" onClick={() => setAll(true)}>
                Mostrar os {num(apps.length)}
              </Button>
            </div>
          )}
        </>
      )}
      <p className="mt-4 text-[12.5px] text-mute">
        Erros de hardware usam o registro <Term k="WHEA" /> do Windows.
      </p>
    </Card>
  )
}
