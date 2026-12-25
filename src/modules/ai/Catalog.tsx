import { ChevronDown, ExternalLink } from 'lucide-react'
import { useState } from 'react'
import { Badge, Button, Card, cn, Resolve, Segmented, Table, Td, Th, Tr, type BadgeTone } from '@/components/ui'
import { useI18n, type PlainKey } from '@/i18n'
import { openExternal } from '@/lib/app'
import { mem, num } from '@/lib/format'
import { useApi } from '@/lib/ipc'
import type { AiCard, AiFit, AiMedia, AiMediaFormat, AiTask, Range } from '@/types/ai'
import { kilo, speedText } from './format'
import { AiTerm } from './shared'

/** The fit in the words of someone choosing what to download. */
export const IDEAL: Record<AiFit, { label: PlainKey; tone: BadgeTone }> = {
  gpu: { label: 'ai.cat.ideal', tone: 'ok' },
  split: { label: 'ai.cat.hybrid', tone: 'warn' },
  ram: { label: 'ai.cat.cpu', tone: 'neutral' },
  no: { label: 'ai.cat.above', tone: 'crit' },
}
const ORDER: AiFit[] = ['gpu', 'split', 'ram', 'no']
const FIRST = 8

interface Line {
  id: string
  name: string
  hint: string
  about: string | null
  size: string
  context: number | null
  moe: boolean
  fit: AiFit
  file: string
  speed: Range | null
  page: string
}

const ofCard = (c: AiCard): Line => {
  const f = c.files[c.best]!
  return {
    id: c.id,
    name: c.name,
    hint: `${c.maker} · ${c.license}`,
    about: c.about,
    size: `${num(c.billions, c.billions < 10 ? 1 : 0, 0)} B`,
    context: c.context,
    moe: c.moe,
    fit: f.plan.fit,
    file: `${f.quant} · ${mem(f.bytes)}`,
    speed: f.plan.tokens,
    page: c.page,
  }
}

const ofMedia = (m: { id: string; name: string; page: string; formats: AiMediaFormat[]; best: string | null }, hint: string): Line => {
  const f = m.formats.find((x) => x.id === m.best) ?? m.formats.at(-1)!
  return { id: m.id, name: m.name, hint, about: null, size: '—', context: null, moe: false, fit: f.fit, file: `${f.id} · ${mem(f.bytes)}`, speed: null, page: m.page }
}

export function Catalog() {
  const { t } = useI18n()
  const [task, setTask] = useState<AiTask>('chat')
  const [all, setAll] = useState(false)
  const q = useApi('ai.catalog')
  const media = useApi('ai.media', undefined, { enabled: task === 'image' || task === 'audio' })
  const lines = (cards: AiCard[], m: AiMedia | undefined): Line[] => {
    const list = cards
      .filter((c) => c.tasks.includes(task))
      .sort((a, b) => ORDER.indexOf(a.files[a.best]!.plan.fit) - ORDER.indexOf(b.files[b.best]!.plan.fit) || b.rank - a.rank)
      .map(ofCard)
    if (task === 'image') list.push(...(m?.images ?? []).map((x) => ofMedia(x, `${x.maker} · ${x.license}`)))
    if (task === 'audio') list.push(...(m?.audio ?? []).map((x) => ofMedia(x, 'OpenAI')).reverse())
    return list.sort((a, b) => ORDER.indexOf(a.fit) - ORDER.indexOf(b.fit))
  }
  return (
    <Card title={t('ai.cat.title')} subtitle={t('ai.cat.about')}>
      <div className="mb-4">
        <Segmented
          className="flex-wrap"
          label={t('ai.cat.task')}
          value={task}
          onChange={(v) => {
            setTask(v)
            setAll(false)
          }}
          options={(['chat', 'code', 'reasoning', 'vision', 'translation', 'audio', 'image', 'light'] as const).map((v) => ({ value: v, label: t(`ai.task.${v}`) }))}
        />
      </div>
      <Resolve q={q}>
        {(cards) => {
          const list = lines(cards, media.data)
          return (
            <>
              <Table>
                <thead>
                  <tr>
                    <Th>{t('ai.matrix.model')}</Th>
                    <Th right>{t('ai.matrix.size')}</Th>
                    <Th right>{t('ai.term.context.name')}</Th>
                    <Th>{t('ai.cat.file')}</Th>
                    <Th right>{t('ai.cat.speed')}</Th>
                    <Th>{t('ai.quants.runs')}</Th>
                    <Th />
                  </tr>
                </thead>
                <tbody>
                  {(all ? list : list.slice(0, FIRST)).map((l) => (
                    <Tr key={l.id}>
                      <Td className="w-full max-w-0">
                        <span className="flex min-w-0 items-baseline gap-2">
                          <span className="shrink-0 font-medium">{l.name}</span>
                          <span className="truncate text-[12.5px] text-mute">{l.hint}</span>
                        </span>
                        {l.about && <span className="block text-[12.5px] leading-[17px] text-mute">{l.about}</span>}
                      </Td>
                      <Td right className="text-mute">
                        {l.moe ? <AiTerm k="moe">{l.size}</AiTerm> : l.size}
                      </Td>
                      <Td right className="text-mute">
                        {l.context ? kilo(l.context) : '—'}
                      </Td>
                      <Td className="num whitespace-nowrap text-mute">{l.file}</Td>
                      <Td right>{l.speed ? speedText(l.speed) : '—'}</Td>
                      <Td>
                        <Badge tone={IDEAL[l.fit].tone}>{t(IDEAL[l.fit].label)}</Badge>
                      </Td>
                      <Td className="whitespace-nowrap">
                        <Pages page={l.page} name={l.name} ollama={task !== 'image' && l.about !== null} />
                      </Td>
                    </Tr>
                  ))}
                </tbody>
              </Table>
              {list.length > FIRST && (
                <Button size="sm" variant="ghost" icon={ChevronDown} className={cn('mt-2 self-start', all && '[&>svg]:rotate-180')} aria-expanded={all} onClick={() => setAll(!all)}>
                  {all ? t('ai.cat.fewer') : t('ai.cat.all', { n: list.length })}
                </Button>
              )}
            </>
          )
        }}
      </Resolve>
      <p className="mt-3 text-[12.5px] text-mute">{t('ai.cat.note')}</p>
    </Card>
  )
}

/** The official pages. Nothing is downloaded from here. */
export function Pages({ page, name, ollama }: { page: string; name: string; ollama: boolean }) {
  return (
    <span className="inline-flex gap-1.5">
      <Button size="sm" icon={ExternalLink} onClick={() => void openExternal(`https://huggingface.co/${page}`)}>
        Hugging Face
      </Button>
      {ollama && (
        <Button size="sm" variant="ghost" onClick={() => void openExternal(`https://ollama.com/search?q=${encodeURIComponent(name)}`)}>
          Ollama
        </Button>
      )}
    </span>
  )
}
