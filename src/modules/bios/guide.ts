import { t } from '@/i18n'
import type { BiosInfo } from '@/types/ipc'

export type TopicId = 'before' | 'xmp' | 'rebar' | 'power' | 'undervolt'

export interface Topic {
  id: TopicId
  title: string
  /** One sentence: what it is and what changes. */
  what: string
  gain: string
  steps: string[]
  /** Precautions and what to do if it goes wrong. */
  care: string[]
  /** How to check it inside alkaline. */
  check?: { text: string; label: string; tab: string }
  links?: { label: string; url: string }[]
}

/** Desktop Raptor Lake (13th and 14th generation), the models affected by the voltage instability. */
export const isRaptorDesktop = (d: BiosInfo) => d.maker === 'intel' && !d.notebook && d.family === 6 && (d.model === 0xb7 || d.model === 0xbf)

export function topics(d: BiosInfo): Topic[] {
  const amd = d.maker === 'amd'
  return [
    {
      id: 'before',
      title: t('bios.before.title'),
      what: t('bios.before.what'),
      gain: t('bios.before.gain'),
      steps: [
        t('bios.before.step1'),
        t('bios.before.step2'),
        t('bios.before.step3'),
        t('bios.before.step4'),
      ],
      care: [
        d.notebook
          ? t('bios.before.careLaptop')
          : t('bios.before.careDesktop'),
        t('bios.before.care2'),
      ],
      links: [{ label: t('bios.before.link'), url: 'https://account.microsoft.com/devices/recoverykey' }],
    },
    {
      id: 'xmp',
      title: t('bios.xmp.title'),
      what: t('bios.xmp.what'),
      gain: t('bios.xmp.gain'),
      steps: [
        t('bios.xmp.step1'),
        t('bios.xmp.step2'),
        t('bios.xmp.step3'),
      ],
      care: [
        ...(d.notebook ? [t('bios.xmp.careLaptop')] : []),
        t('bios.xmp.care1'),
        t('bios.xmp.care2'),
        t('bios.xmp.care3'),
      ],
      check: { text: t('bios.xmp.check'), label: t('bios.xmp.go'), tab: 'bench.ram' },
    },
    {
      id: 'rebar',
      title: 'Resizable BAR',
      what: t('bios.rebar.what'),
      gain: t('bios.rebar.gain'),
      steps: [
        t('bios.rebar.step1'),
        t('bios.rebar.step2'),
        t('bios.rebar.step3'),
        t('bios.rebar.step4'),
      ],
      care: [
        d.uefi === false
          ? t('bios.rebar.careLegacy')
          : d.uefi
            ? t('bios.rebar.careUefi')
            : t('bios.rebar.careUnknown'),
        ...(d.notebook ? [t('bios.rebar.careLaptop')] : []),
      ],
      check: { text: t('bios.rebar.check'), label: t('bios.rebar.go'), tab: 'hw.gpu' },
      ...(d.uefi === false ? { links: [{ label: t('bios.rebar.link'), url: 'https://learn.microsoft.com/windows/deployment/mbr-to-gpt' }] } : {}),
    },
    amd
      ? {
          id: 'power',
          title: t('bios.pbo.title'),
          what: t('bios.pbo.what'),
          gain: t('bios.pbo.gain'),
          steps: [
            t('bios.pbo.step1'),
            t('bios.pbo.step2'),
            t('bios.pbo.step3'),
            t('bios.pbo.step4'),
          ],
          care: [
            t('bios.pbo.care1'),
            t('bios.pbo.care2'),
            t('bios.pbo.care3'),
          ],
          check: { text: t('bios.pbo.check'), label: t('bios.pbo.go'), tab: 'bench.stability' },
        }
      : {
          id: 'power',
          title: t('bios.limits.title'),
          what: t('bios.limits.what'),
          gain: t('bios.limits.gain'),
          steps: [
            t('bios.limits.step1'),
            t('bios.limits.step2'),
            t('bios.limits.step3'),
          ],
          care: [
            ...(d.notebook ? [t('bios.limits.careLaptop')] : []),
            t('bios.limits.care'),
          ],
          check: { text: t('bios.limits.check'), label: t('bios.limits.go'), tab: 'hw.throttling' },
        },
    {
      id: 'undervolt',
      title: t('bios.undervolt.title'),
      what: t('bios.undervolt.what'),
      gain: t('bios.undervolt.gain'),
      steps: [
        t('bios.undervolt.nvidia'),
        t('bios.undervolt.amd'),
        amd ? t('bios.undervolt.cpuAmd') : t('bios.undervolt.cpuIntel'),
        t('bios.undervolt.test'),
      ],
      care: [
        ...(amd ? [] : [t('bios.undervolt.careIntel')]),
        ...(d.notebook ? [t('bios.undervolt.careLaptop')] : []),
        t('bios.undervolt.signs'),
        t('bios.undervolt.noRisk'),
      ],
      check: { text: t('bios.undervolt.check'), label: t('bios.undervolt.go'), tab: 'bench.tuning' },
    },
  ]
}
