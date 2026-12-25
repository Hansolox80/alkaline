import { RotateCcw } from 'lucide-react'
import { useEffect, useState } from 'react'
import { Button, Card, NumberInput, Segmented, Slider, TextArea, Toggle } from '@/components/ui'
import { useI18n } from '@/i18n'
import { num } from '@/lib/format'
import type { AiSampling } from '@/types/ai'
import { saveAi } from './shared'

type Knob = 'temperature' | 'topP' | 'topK' | 'minP' | 'repeatPenalty' | 'maxTokens'
const KNOBS: { id: Knob; min: number; max: number; step: number; digits: number }[] = [
  { id: 'temperature', min: 0, max: 2, step: 0.05, digits: 2 },
  { id: 'topP', min: 0, max: 1, step: 0.01, digits: 2 },
  { id: 'topK', min: 0, max: 200, step: 1, digits: 0 },
  { id: 'minP', min: 0, max: 1, step: 0.01, digits: 2 },
  { id: 'repeatPenalty', min: 1, max: 2, step: 0.01, digits: 2 },
  { id: 'maxTokens', min: 128, max: 8192, step: 128, digits: 0 },
]
const DEFAULTS: Omit<AiSampling, 'system'> = { temperature: 0.7, topP: 0.95, topK: 40, minP: 0.05, repeatPenalty: 1, maxTokens: 1024, seed: null, think: true }
const PRESETS = ['tech', 'code', 'direct', 'creative'] as const

/** How the next word is chosen, and the instructions that the model reads first. */
export function SamplingPanel({ saved, className }: { saved: AiSampling; className?: string }) {
  const { t } = useI18n()
  const [s, setS] = useState(saved)
  useEffect(() => setS(saved), [saved])
  const save = (patch: Partial<AiSampling>) => {
    const next = { ...s, ...patch }
    setS(next)
    void saveAi({ sampling: next })
  }
  const preset = !s.system.trim() ? 'none' : (PRESETS.find((p) => t(`ai.preset.${p}Text`) === s.system) ?? '')
  return (
    <Card title={t('ai.sample.title')} subtitle={t('ai.sample.about')} {...(className && { className })}>
      <div className="flex flex-col gap-4 text-[13px]">
        {KNOBS.map((k) => {
          const name = t(`ai.sample.${k.id}`)
          return (
            <div key={k.id}>
              <div className="mb-2 flex items-baseline justify-between gap-3">
                <Explained tip={t(`ai.sample.${k.id}Tip`)}>{name}</Explained>
                <span className="num font-medium">{num(s[k.id], k.digits)}</span>
              </div>
              <Slider label={name} min={k.min} max={k.max} step={k.step} value={s[k.id]} onChange={(v) => setS({ ...s, [k.id]: v })} onCommit={(v) => v !== saved[k.id] && save({ [k.id]: v })} />
            </div>
          )
        })}
        <div className="flex min-h-9 items-center justify-between gap-3">
          <Explained tip={t('ai.sample.seedTip')}>{t('ai.sample.seed')}</Explained>
          <span className="flex items-center gap-2">
            {s.seed !== null && <NumberInput label={t('ai.sample.seed')} width="w-28" min={0} max={2_147_483_647} value={s.seed} onCommit={(seed) => save({ seed })} />}
            <Toggle label={t('ai.sample.seed')} checked={s.seed !== null} onChange={(on) => save({ seed: on ? 42 : null })} />
          </span>
        </div>
        <div className="flex items-center justify-between gap-3">
          <Explained tip={t('ai.sample.thinkTip')}>{t('ai.sample.think')}</Explained>
          <Toggle label={t('ai.sample.think')} checked={s.think} onChange={(think) => save({ think })} />
        </div>
        <div className="border-t border-line-soft pt-4">
          <div className="font-medium">{t('ai.sample.system')}</div>
          <div className="mb-2 text-[12.5px] text-mute">{t('ai.sample.systemHint')}</div>
          <Segmented
            label={t('ai.sample.system')}
            className="mb-2 flex-wrap"
            value={preset}
            onChange={(p) => save({ system: p === 'none' || p === '' ? '' : t(`ai.preset.${p}Text`) })}
            options={(['none', ...PRESETS] as const).map((p) => ({ value: p, label: t(`ai.preset.${p}`) }))}
          />
          <TextArea aria-label={t('ai.sample.system')} rows={5} maxLength={8000} value={s.system} onChange={(e) => setS({ ...s, system: e.target.value })} onBlur={() => s.system !== saved.system && save({})} />
        </div>
        <Button size="sm" variant="ghost" icon={RotateCcw} className="self-start" onClick={() => save(DEFAULTS)}>
          {t('ai.sample.reset')}
        </Button>
      </div>
    </Card>
  )
}

const Explained = ({ tip, children }: { tip: string; children: string }) => (
  <span tabIndex={0} data-tip={tip} className="underline decoration-faint decoration-dotted underline-offset-[3px]">
    {children}
  </span>
)
