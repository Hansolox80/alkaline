import { Checkbox } from '@/components/ui'
import { useI18n } from '@/i18n'
import { mem } from '@/lib/format'
import type { AiVram } from '@/types/ai'

/** Programs that hold memory of the card, to choose which ones to close. */
export function VramUsers({ users, marked, disabled, onChange, className }: { users: AiVram['users']; marked: string[]; disabled: boolean; onChange: (marked: string[]) => void; className?: string }) {
  const { t } = useI18n()
  return (
    <ul className={className}>
      {users.map((u) => (
        <li key={u.exe} className="flex items-center gap-3 border-b border-line-soft py-2 text-[13px]">
          <Checkbox label={u.title} checked={u.closable && marked.includes(u.exe)} disabled={!u.closable || disabled} onChange={(on) => onChange(on ? [...marked, u.exe] : marked.filter((x) => x !== u.exe))} />
          <span className="min-w-0 flex-1 truncate" data-tip={u.closable ? undefined : t('ai.hogs.locked')}>
            {u.title}
            {u.title !== u.exe && <span className="ml-2 text-mute">{u.exe}</span>}
          </span>
          <span className="num shrink-0">{mem(u.dedicated)}</span>
        </li>
      ))}
    </ul>
  )
}
