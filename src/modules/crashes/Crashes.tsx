import { ChevronDown, Copy, FileSearch, Lock, ShieldCheck } from 'lucide-react'
import { useMemo, useState } from 'react'
import { Advice, Badge, Button, Card, Empty, KV, Note, Page, Resolve, Segmented, SeverityIcon, Table, Td, Term, Th, Tr, cn, useGrowing } from '@/components/ui'
import { t, useI18n, type PlainKey } from '@/i18n'
import { copy } from '@/lib/copy'
import { ago, dateTime, facts, num } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import { elevate, go } from '@/lib/nav'
import type { AppCrash, CrashItem, CrashReport } from '@/types/ipc'

const KINDS: Record<CrashItem['kind'], PlainKey> = {
  bugcheck: 'crashes.bugcheck',
  power: 'crashes.power',
  whea: 'crashes.whea',
  video: 'crashes.video',
}
const ORDER = ['bugcheck', 'power', 'whea', 'video'] as const

export default function Crashes() {
  const { t } = useI18n()
  const q = useApi('crashes.list')
  return (
    <Page title={t('nav.hw.crashes.title')} subtitle={t('crashes.subtitle')}>
      <Resolve q={q} loading={t('crashes.loading')}>
        {(d) => <Report d={d} />}
      </Resolve>
    </Page>
  )
}

function Report({ d }: { d: CrashReport }) {
  const { t } = useI18n()
  const [kind, setKind] = useState<CrashItem['kind'] | 'all'>('all')
  const [open, setOpen] = useState<string | null>(d.items[0]?.id ?? null)
  const count = useMemo(() => Object.fromEntries(ORDER.map((k) => [k, d.items.filter((i) => i.kind === k).length])) as Record<CrashItem['kind'], number>, [d])
  const shown = kind === 'all' ? d.items : d.items.filter((i) => i.kind === kind)
  const [most, end] = useGrowing(shown.length)
  return (
    <>
      {d.dumps === 'requires_admin' && (
        <Note
          icon={Lock}
          action={
            <Button size="sm" onClick={() => void elevate()}>
              {t('common.restartAsAdmin')}
            </Button>
          }
        >
          {t('crashes.adminOnly')}
        </Note>
      )}
      <Card
        title={t('crashes.lastDays', { n: d.days })}
        subtitle={d.items.length ? t('crashes.count', { n: d.items.length }) : undefined}
        action={
          d.items.length > 0 && (
            <Segmented
              label={t('crashes.kind')}
              value={kind}
              onChange={setKind}
              options={[
                { value: 'all' as const, label: t('common.everything') },
                ...ORDER.map((k) => ({ value: k, label: `${t(KINDS[k])} ${num(count[k])}`, disabled: count[k] === 0 })),
              ]}
            />
          )
        }
      >
        {d.items.length === 0 ? (
          <Empty icon={ShieldCheck} title={t('crashes.none')}>
            {t('crashes.noneHint')}
          </Empty>
        ) : (
          <ul className="flex flex-col">
            {shown.slice(0, most).map((i) => (
              <Item key={i.id} i={i} open={open === i.id} onToggle={() => setOpen(open === i.id ? null : i.id)} />
            ))}
          </ul>
        )}
        {end}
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
    i.stack.length > 0 && t('crashes.stack', { n: i.stack.length, list: i.stack.join(', ') }),
    ...i.details.map(([k, v]) => `${k}: ${v}`),
  ]
    .filter(Boolean)
    .join('\n')
}

function Item({ i, open, onToggle }: { i: CrashItem; open: boolean; onToggle: () => void }) {
  const { t } = useI18n()
  return (
    <li className="border-b border-line-soft last:border-0">
      <button type="button" aria-expanded={open} onClick={onToggle} className="flex min-h-16 w-full items-center gap-3 py-3 text-left">
        <SeverityIcon severity={i.severity} size={17} />
        <span className="min-w-0 flex-1">
          <span className="block truncate font-medium">{i.title}</span>
          <span className="num block truncate text-[12.5px] text-mute">
            {facts([i.code, i.name, i.driver])}
          </span>
        </span>
        {i.count > 1 && <Badge>{t('crashes.records', { n: i.count })}</Badge>}
        <span className="num shrink-0 text-right text-[13px] text-mute">
          {dateTime(i.ts)}
          <span className="block text-[12px]">{ago(i.ts)}</span>
        </span>
        <ChevronDown size={16} className={cn('shrink-0 text-mute transition-transform', open && 'rotate-180')} aria-hidden />
      </button>
      {/* The details start under the title: 17 px of the icon and 12 of the gap. */}
      {open && (
        <div className="animate-enter pb-5 pl-[29px]">
          <p className="selectable max-w-3xl text-mute">{i.what}</p>
          <div className="mt-4 grid gap-x-10 gap-y-4 lg:grid-cols-2">
            <List title={t('crashes.causes')} items={i.causes} />
            <List title={t('crashes.steps')} items={i.steps} ordered />
          </div>
          {(i.stack.length > 0 || i.details.length > 0) && (
            <div className="mt-4 max-w-3xl">
              <KV
                rows={[
                  i.stack.length > 0 && [t('crashes.thirdParty'), i.stack.join(', ')],
                  ...i.details.map(([k, v]): [string, string] => [k, v]),
                ]}
              />
            </div>
          )}
          <div className="mt-4 flex gap-2">
            <Button size="sm" icon={Copy} onClick={() => void copy(asText(i), t('crashes.copied'))}>
              {t('crashes.copy')}
            </Button>
            {i.kind === 'power' && (
              <Button size="sm" onClick={() => go('overview.blackbox')}>
                {t('crashes.seeBlackbox')}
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
  const { t, rich } = useI18n()
  const [all, setAll] = useState(false)
  const shown = all ? apps : apps.slice(0, 8)
  // The advice is about the part of the program that failed, and the same part can bring several programs down.
  const advice = [...new Map(shown.flatMap((a) => (a.module && a.hint ? [[a.module, { name: a.module, text: a.hint }] as const] : []))).values()]
  return (
    <Card title={t('crashes.apps')} subtitle={apps.length ? t('crashes.appsHint') : undefined}>
      {apps.length === 0 ? (
        <Empty icon={FileSearch} title={t('crashes.noApps')} />
      ) : (
        <>
          <Table>
            <thead>
              <tr>
                <Th>{t('common.program')}</Th>
                <Th>{t('crashes.module')}</Th>
                <Th right>{t('crashes.times')}</Th>
                <Th right>{t('crashes.last')}</Th>
              </tr>
            </thead>
            <tbody>
              {shown.map((a) => (
                <Tr key={`${a.app}${a.module}${a.code}${a.hang}`}>
                  <Td grow sub={a.what} className="selectable">
                    {a.app}
                  </Td>
                  <Td sub={a.code ?? ''} className="num selectable">
                    {a.module ?? '—'}
                  </Td>
                  <Td right>{num(a.count)}</Td>
                  <Td right className="whitespace-nowrap text-mute">
                    {dateTime(a.last)}
                  </Td>
                </Tr>
              ))}
            </tbody>
          </Table>
          <Advice items={advice} />
          {apps.length > shown.length && (
            <div className="mt-3">
              <Button size="sm" variant="ghost" className="flush-left" onClick={() => setAll(true)}>
                {t('crashes.showAll', { n: num(apps.length) })}
              </Button>
            </div>
          )}
        </>
      )}
      <p className="mt-4 text-[12.5px] text-mute">
        {rich('crashes.whea1', { whea: <Term k="WHEA" /> })}
      </p>
    </Card>
  )
}
