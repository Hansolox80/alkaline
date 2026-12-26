import { useState } from 'react'
import { Card, Resolve, Segmented, Table, Td, Th, Tr, type BadgeTone } from '@/components/ui'
import { useI18n, type PlainKey } from '@/i18n'
import { openExternal } from '@/lib/app'
import { useApi } from '@/lib/ipc'
import type { AiFit, AiTask } from '@/types/ai'
import { linesFor } from './describe'
import { kilo } from './format'
import { FitCell, Params } from './shared'

/** The fit in the words of someone choosing what to download. */
export const IDEAL: Record<AiFit, { label: PlainKey; tone: BadgeTone }> = {
  gpu: { label: 'ai.cat.ideal', tone: 'ok' },
  split: { label: 'ai.cat.hybrid', tone: 'warn' },
  ram: { label: 'ai.cat.cpu', tone: 'neutral' },
  no: { label: 'ai.cat.above', tone: 'crit' },
}
const FIRST = 5

export function Catalog() {
  const { t } = useI18n()
  const [task, setTask] = useState<AiTask>('chat')
  const [all, setAll] = useState(false)
  const q = useApi('ai.catalog')
  const media = useApi('ai.media', undefined, { enabled: task === 'image' || task === 'audio' })
  return (
    <Card title={t('ai.cat.title')} info={`${t('ai.cat.about')} ${t('ai.cat.note')}`}>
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
                    <Th>{t('ai.cat.speed')}</Th>
                    <Th right>{t('ai.cat.pages')}</Th>
                  </tr>
                </thead>
                <tbody>
                  {(all ? list : list.slice(0, FIRST)).map((l) => (
                    <Tr key={l.id}>
                      <Td className="w-full max-w-0">
                        <span className="block truncate" data-tip={l.about ?? undefined}>
                          {l.name} <span className="ml-1 text-[13px] text-mute">{l.about ?? l.hint}</span>
                        </span>
                      </Td>
                      <Td right className="hidden text-mute xl:table-cell">
                        {l.billions === null ? '—' : <Params billions={l.billions} active={l.active} />}
                      </Td>
                      <Td right className="hidden text-mute xl:table-cell">
                        {l.context ? kilo(l.context) : '—'}
                      </Td>
                      <Td className="num hidden whitespace-nowrap text-mute xl:table-cell">{l.file}</Td>
                      <Td>
                        <FitCell plan={{ fit: l.fit, tokens: l.speed }} />
                      </Td>
                      <Td right>
                        <Pages page={l.page} name={l.name} ollama={task !== 'image' && l.about !== null} />
                      </Td>
                    </Tr>
                  ))}
                </tbody>
              </Table>
              {list.length > FIRST && (
                <button type="button" className="mt-3 self-start text-[13px] text-mute hover:text-ink" aria-expanded={all} onClick={() => setAll(!all)}>
                  {all ? t('ai.common.less') : t('ai.common.all', { n: list.length })}
                </button>
              )}
            </>
          )
        }}
      </Resolve>
    </Card>
  )
}

/** The official pages. Nothing is downloaded from here. */
export function Pages({ page, name, ollama }: { page: string; name: string; ollama: boolean }) {
  const link = 'text-[13px] text-mute underline decoration-faint underline-offset-[3px] hover:text-ink'
  return (
    <span className="inline-flex gap-3 whitespace-nowrap">
      <button type="button" className={link} onClick={() => void openExternal(`https://huggingface.co/${page}`)}>
        Hugging Face
      </button>
      {ollama && (
        <button type="button" className={link} onClick={() => void openExternal(`https://ollama.com/search?q=${encodeURIComponent(name)}`)}>
          Ollama
        </button>
      )}
    </span>
  )
}
