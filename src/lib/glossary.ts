import { t, type PlainKey } from '@/i18n'
import { apart } from './format'

/** Short explanations shown in tooltips and in the command palette. */
const TEXTS = {
  XMP: 'glossary.xmp',
  HAGS: 'glossary.hags',
  DPC: 'glossary.dpc',
  WHEA: 'glossary.whea',
  TBW: 'glossary.tbw',
  Bufferbloat: 'glossary.bufferbloat',
  Throttling: 'glossary.throttling',
  Hotspot: 'glossary.hotspot',
  'S.M.A.R.T.': 'glossary.smart',
  'Resizable BAR': 'glossary.rebar',
  '1% low': 'glossary.low1',
  Frametime: 'glossary.frametime',
  VRAM: 'glossary.vram',
  TDP: 'glossary.tdp',
  VRM: 'glossary.vrm',
  Jitter: 'glossary.jitter',
  PSU: 'glossary.psu',
  PCIe: 'glossary.pcie',
  VBS: 'glossary.vbs',
  TPM: 'glossary.tpm',
  NVMe: 'glossary.nvme',
  'DWM/WDDM': 'glossary.wddm',
  PawnIO: 'glossary.pawnio',
  Overlay: 'glossary.overlay',
  NKRO: 'glossary.nkro',
  'Polling rate': 'glossary.polling',
  Quantization: 'glossary.quantization',
  'Tokens per second': 'glossary.tokens',
  Chatter: 'glossary.chatter',
} as const

export type Term = keyof typeof TEXTS
export const TERMS = Object.keys(TEXTS) as Term[]

/** Most terms are the same everywhere. These change with the language. */
const NAMES: Partial<Record<Term, PlainKey>> = {
  Quantization: 'glossary.quantizationName',
  'Tokens per second': 'glossary.tokensName',
}

export function termName(k: Term): string {
  const name = NAMES[k]
  return name ? t(name) : k
}

export function termText(k: Term): string {
  return k === 'Hotspot' ? t('glossary.hotspot', { range: apart(10, 20) }) : t(TEXTS[k])
}
