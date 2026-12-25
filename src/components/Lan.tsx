import { ShieldAlert } from 'lucide-react'
import { Button, Note } from '@/components/ui'
import { useI18n } from '@/i18n'
import { useApp } from '@/lib/app'
import { elevate } from '@/lib/nav'
import type { AiShare } from '@/types/ai'

/** QR code drawn by the backend. White background in both themes: many cameras can't read an inverted code. */
export function QrCode({ qr, label }: { qr: { size: number; path: string }; label: string }) {
  return (
    <svg viewBox={`-4 -4 ${qr.size + 8} ${qr.size + 8}`} className="size-52 shrink-0 rounded-xl border border-line" role="img" aria-label={label} shapeRendering="crispEdges">
      <rect x={-4} y={-4} width={qr.size + 8} height={qr.size + 8} fill="#fff" />
      <path d={qr.path} fill="#000" />
    </svg>
  )
}

/** Windows Firewall keeps the other devices out, with the way to let the local network in. */
export function FirewallNote({ state, onAllow }: { state: AiShare['firewall']; onAllow: () => void }) {
  const { t } = useI18n()
  const elevated = useApp()?.elevated ?? false
  if (state !== 'blocked' && state !== 'ask') return null
  return (
    <Note
      icon={ShieldAlert}
      tone={state === 'blocked' ? 'warn' : 'neutral'}
      action={
        elevated ? (
          <Button size="sm" onClick={onAllow}>
            {t('remote.allow')}
          </Button>
        ) : (
          <Button size="sm" onClick={() => void elevate()}>
            {t('common.restartAsAdmin')}
          </Button>
        )
      }
    >
      {state === 'blocked' ? t('remote.blocked') : t('remote.noRule')}
    </Note>
  )
}
