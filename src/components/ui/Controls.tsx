import { Search } from 'lucide-react'
import { useEffect, useId, useState, type ComponentProps, type InputHTMLAttributes, type ReactNode } from 'react'
import { useI18n } from '@/i18n'
import { parseNumber } from '@/lib/parse'
import { celsius, degrees, tempUnit } from '@/lib/units'
import { cn } from './cn'

export function Toggle({
  checked,
  onChange,
  label,
  disabled,
}: {
  checked: boolean
  onChange: (v: boolean) => void
  label: string
  disabled?: boolean | undefined
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={cn(
        'boxed relative h-[22px] w-10 shrink-0 rounded-full border transition-colors duration-150 disabled:opacity-45',
        checked ? 'border-transparent bg-fill-2' : 'border-line-strong bg-track',
      )}
    >
      <span
        className={cn(
          'absolute top-1/2 left-[3px] size-3.5 -translate-y-1/2 rounded-full transition-transform duration-150',
          checked ? 'translate-x-[18px] bg-canvas' : 'bg-fill',
        )}
      />
    </button>
  )
}

/** Settings row: title, explanation and the control on the right. */
export function SettingRow({ title, hint, children }: { title: ReactNode; hint?: ReactNode; children: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-6 border-b border-line-soft py-3.5 last:border-0 last:pb-0 first:pt-0">
      <div className="min-w-0">
        <div className="font-medium">{title}</div>
        {hint && <div className="mt-0.5 text-[13px] text-mute">{hint}</div>}
      </div>
      <div className="flush-end flex shrink-0 items-center gap-2">{children}</div>
    </div>
  )
}

export interface Option<T extends string | number> {
  value: T
  label: ReactNode
  disabled?: boolean
  tip?: string
}

export function Segmented<T extends string | number>({
  options,
  value,
  onChange,
  label,
  className,
}: {
  options: readonly Option<T>[]
  value: T
  onChange: (v: T) => void
  label: string
  className?: string
}) {
  return (
    <div role="radiogroup" aria-label={label} className={cn('inline-flex min-h-9 w-fit rounded-lg border border-line bg-track p-0.5', className)}>
      {options.map((o) => (
        <button
          key={o.value}
          type="button"
          role="radio"
          aria-checked={o.value === value}
          disabled={o.disabled}
          data-tip={o.tip}
          onClick={() => onChange(o.value)}
          className={cn(
            'num min-h-[30px] rounded-md px-3 text-[13px] whitespace-nowrap transition-colors disabled:opacity-40',
            o.value === value ? 'bg-chosen font-medium text-ink shadow-[0_1px_2px_rgba(0,0,0,.12)]' : 'text-mute hover:text-ink',
          )}
        >
          {o.label}
        </button>
      ))}
    </div>
  )
}

export function Select<T extends string | number>({
  options,
  value,
  onChange,
  label,
  className,
  disabled,
}: {
  /** Neighbors with the same group appear under its name. */
  options: readonly { value: T; label: string; group?: string }[]
  value: T
  onChange: (v: T) => void
  label: string
  className?: string
  disabled?: boolean | undefined
}) {
  const groups: { name: string | undefined; list: typeof options }[] = []
  for (const o of options) {
    const last = groups.at(-1)
    if (last && last.name === o.group) last.list = [...last.list, o]
    else groups.push({ name: o.group, list: [o] })
  }
  const items = (list: typeof options) =>
    list.map((o) => (
      <option key={o.value} value={o.value}>
        {o.label}
      </option>
    ))
  return (
    <select
      aria-label={label}
      value={value}
      disabled={disabled}
      onChange={(e) => {
        const o = options.find((x) => String(x.value) === e.target.value)
        if (o) onChange(o.value)
      }}
      className={cn(
        // A choice that doesn't fit ends in "…", and the tooltip shows all of it.
        'h-9 truncate rounded-lg border border-line bg-track px-2.5 pr-8 text-[13.5px] text-ink hover:border-line-strong disabled:opacity-45 [&_optgroup]:bg-raised [&_option]:bg-raised',
        className,
      )}
    >
      {groups.map((g, i) =>
        g.name ? (
          <optgroup key={i} label={g.name}>
            {items(g.list)}
          </optgroup>
        ) : (
          items(g.list)
        ),
      )}
    </select>
  )
}

export function TextInput({ className, ...rest }: InputHTMLAttributes<HTMLInputElement>) {
  return (
    <input
      type="text"
      spellCheck={false}
      autoComplete="off"
      className={cn(
        'selectable h-9 rounded-lg border border-line bg-track px-3 text-[13.5px] text-ink placeholder:text-faint hover:border-line-strong',
        className,
      )}
      {...rest}
    />
  )
}

/** The room of its scrollbar is always there: the words don't move when the text gets longer than the field. */
export function TextArea({ className, ...rest }: ComponentProps<'textarea'>) {
  return (
    <textarea
      spellCheck={false}
      className={cn(
        'selectable w-full resize-none rounded-lg border border-line bg-track py-2.5 pr-0.5 pl-3 text-[13.5px] leading-5 text-ink [scrollbar-gutter:stable] placeholder:text-faint hover:border-line-strong',
        className,
      )}
      {...rest}
    />
  )
}

export function SearchInput({
  value,
  onChange,
  placeholder,
  className,
}: {
  value: string
  onChange: (v: string) => void
  placeholder: string
  className?: string
}) {
  return (
    <label className={cn('relative block', className)}>
      <Search size={15} className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-mute" aria-hidden />
      <TextInput
        role="searchbox"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        placeholder={placeholder}
        aria-label={placeholder}
        className="w-full pl-9"
      />
    </label>
  )
}

/** Number with a unit. Accepts a comma or a point and only confirms values inside the range. */
export function NumberInput({
  value,
  onCommit,
  min,
  max,
  digits = 0,
  pad = digits,
  unit,
  label,
  width = 'w-28',
  disabled,
}: {
  value: number
  onCommit: (v: number) => void
  min: number
  max: number
  /** Most decimal places accepted. */
  digits?: number
  /** Fewest decimal places shown. */
  pad?: number
  unit?: string
  label: string
  width?: string
  disabled?: boolean | undefined
}) {
  const { lang } = useI18n()
  const show = (v: number) => {
    let s = v.toFixed(digits)
    for (let extra = digits - pad; extra > 0 && s.endsWith('0'); extra--) s = s.slice(0, -1)
    return lang === 'en' ? s : s.replace('.', ',')
  }
  const [text, setText] = useState(show(value))
  useEffect(() => setText(show(value)), [value, digits, lang])
  const commit = () => {
    const v = parseNumber(text, digits, lang)
    if (!Number.isFinite(v) || text.trim() === '') {
      setText(show(value))
      return
    }
    const c = Math.min(max, Math.max(min, v))
    setText(show(c))
    if (c !== value) onCommit(c)
  }
  return (
    <span className={cn('relative inline-block', width)}>
      <TextInput
        inputMode="decimal"
        aria-label={label}
        value={text}
        disabled={disabled}
        onChange={(e) => setText(e.target.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === 'Enter') e.currentTarget.blur()
          if (e.key === 'Escape') setText(show(value))
        }}
        className="num w-full disabled:opacity-45"
        style={unit ? { paddingRight: `calc(${unit.length}ch + 1.375rem)` } : undefined}
      />
      {unit && <span className="pointer-events-none absolute top-1/2 right-3 -translate-y-1/2 text-[12.5px] text-mute">{unit}</span>}
    </span>
  )
}

/** Temperature in the chosen unit. The value and the limits go in and out in °C. */
export function TempInput({ value, min, max, onCommit, ...rest }: Omit<ComponentProps<typeof NumberInput>, 'unit' | 'digits'>) {
  return <NumberInput value={Math.round(degrees(value))} min={Math.round(degrees(min))} max={Math.round(degrees(max))} unit={tempUnit()} onCommit={(v) => onCommit(Math.round(celsius(v)))} {...rest} />
}

export function Slider({
  value,
  onChange,
  onCommit,
  min,
  max,
  step = 1,
  label,
  disabled,
  className,
}: {
  value: number
  onChange: (v: number) => void
  onCommit?: (v: number) => void
  min: number
  max: number
  step?: number
  label: string
  disabled?: boolean | undefined
  className?: string
}) {
  const id = useId()
  const p = ((value - min) / (max - min || 1)) * 100
  return (
    <input
      id={id}
      type="range"
      aria-label={label}
      min={min}
      max={max}
      step={step}
      value={value}
      disabled={disabled}
      onChange={(e) => onChange(Number(e.target.value))}
      onPointerUp={(e) => onCommit?.(Number(e.currentTarget.value))}
      onKeyUp={(e) => onCommit?.(Number(e.currentTarget.value))}
      // Starting at the border keeps the gradient from beginning again at the right end.
      style={{ background: `linear-gradient(to right, var(--fill) ${p}%, var(--track) ${p}%) border-box` }}
      className={cn('slider h-1.5 w-full appearance-none rounded-full border border-line-soft disabled:opacity-45', className)}
    />
  )
}

export function Checkbox({
  checked,
  onChange,
  label,
  disabled,
  indeterminate,
}: {
  checked: boolean
  onChange: (v: boolean) => void
  label: string
  disabled?: boolean | undefined
  indeterminate?: boolean
}) {
  return (
    <input
      type="checkbox"
      aria-label={label}
      checked={checked}
      disabled={disabled}
      ref={(el) => {
        if (el) el.indeterminate = Boolean(indeterminate && !checked)
      }}
      onChange={(e) => onChange(e.target.checked)}
      // As a block, it doesn't sit on the baseline of a line of text, which would leave it above the middle of a table row.
      className="block size-4 shrink-0 accent-fill-2 disabled:opacity-40"
    />
  )
}
