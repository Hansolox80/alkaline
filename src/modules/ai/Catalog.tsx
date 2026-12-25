import { ChevronDown, ExternalLink } from 'lucide-react'
import { useState } from 'react'
import { Badge, Button, Card, cn, Resolve, Segmented, Table, Td, Th, Tr, type BadgeTone } from '@/components/ui'
import { useI18n, type PlainKey } from '@/i18n'
import { openExternal } from '@/lib/app'
import { useApi } from '@/lib/ipc'
import type { AiFit, AiTask } from '@/types/ai'
import { linesFor } from './describe'
import { kilo, speedText } from './format'
import { AiTerm } from './shared'

/** The fit in the words of someone choosing what to download. */
export const IDEAL: Record<AiFit, { label: PlainKey; tone: BadgeTone }> = {
  gpu: { label: 'ai.cat.ideal', tone: 'ok' },
  split: { label: 'ai.cat.hybrid', tone: 'warn' },
  ram: { label: 'ai.cat.cpu', tone: 'neutral' },
  no: { label: 'ai.cat.above', tone: 'crit' },
}
const FIRST = 8

export function Catalog() {
  const { t } = useI18n()
  const [task, setTask] = useState<AiTask>('chat')
  const [all, setAll] = useState(false)
  const q = useApi('ai.catalog')
  const media = useApi('ai.media', undefined, { enabled: task === 'image' || task === 'audio' })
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
          const list = linesFor(task, cards, media.data)
          return (
            <>
              <Table>
                <thead>
                  <tr>
                    <Th>{t('ai.matrix.model')}</Th>
                    <Th right className="hidden xl:table-cell">
                      {t('ai.matrix.size')}
                    </Th>
                    <Th right className="hidden xl:table-cell">
                      {t('ai.term.context.name')}
                    </Th>
                    <Th className="hidden xl:table-cell">{t('ai.cat.file')}</Th>
                    <Th right>{t('ai.cat.speed')}</Th>
                    <Th>{t('ai.quants.runs')}</Th>
                  </tr>
                </thead>
                <tbody>
                  {(all ? list : list.slice(0, FIRST)).map((l) => (
                    <Tr key={l.id}>
                      <Td className="w-full max-w-0">
                        <span className="flex flex-wrap items-baseline gap-x-2">
                          <span className="font-medium">{l.name}</span>
                          <span className="text-[12.5px] text-mute">{l.hint}</span>
                        </span>
                        {l.about && <span className="block text-[12.5px] leading-[17px] text-mute">{l.about}</span>}
                        <span className="num mt-0.5 block text-[12.5px] text-mute xl:hidden">{[l.size, l.context && t('ai.pick.context', { n: kilo(l.context) }), l.file].filter(Boolean).join(' · ')}</span>
                      </Td>
                      <Td right className="hidden text-mute xl:table-cell">
                        {l.moe ? <AiTerm k="moe">{l.size}</AiTerm> : l.size}
                      </Td>
                      <Td right className="hidden text-mute xl:table-cell">
                        {l.context ? kilo(l.context) : '—'}
                      </Td>
                      <Td className="num hidden whitespace-nowrap text-mute xl:table-cell">{l.file}</Td>
                      <Td right>{l.speed ? speedText(l.speed) : '—'}</Td>
                      <Td className="whitespace-nowrap">
                        <span className="flex flex-col items-start gap-1.5">
                          <Badge tone={IDEAL[l.fit].tone}>{t(IDEAL[l.fit].label)}</Badge>
                          <Pages page={l.page} name={l.name} ollama={task !== 'image' && l.about !== null} />
                        </span>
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
