import { BookOpen, FolderOpen, Moon, Package, RefreshCw, Search, Settings, ShieldCheck, Undo2, type LucideIcon } from 'lucide-react'
import { useEffect, useMemo, useRef, useState } from 'react'
import { cn } from '@/components/ui'
import { useI18n, type I18n } from '@/i18n'
import { appStore, toggleTheme } from '@/lib/app'
import { fold } from '@/lib/format'
import { TERMS, termName, termText } from '@/lib/glossary'
import { api } from '@/lib/ipc'
import { elevate, go, SETTINGS } from '@/lib/nav'
import { createStore, useStore } from '@/lib/store'
import { PILLARS, titleOf } from '@/modules/registry'

export const paletteOpen = createStore(false)

interface Item {
  id: string
  group: 'screens' | 'actions' | 'glossary'
  title: string
  hint: string
  icon: LucideIcon
  haystack: string
  run?: () => void
}

function buildItems(t: I18n['t']): Item[] {
  const app = appStore.get()
  const screens = PILLARS.flatMap((p) =>
    p.tabs.map(({ id, icon }): Item => {
      const title = titleOf(t, id)
      const about = t(`nav.${id}.about`)
      return { id, group: 'screens', title, hint: about, icon, haystack: fold(`${title} ${titleOf(t, p.id)} ${about} ${t(`nav.${id}.words`)}`), run: () => go(id) }
    }),
  )
  const act = (id: string, title: string, hint: string, icon: LucideIcon, run: () => void): Item => ({
    id,
    group: 'actions',
    title,
    hint,
    icon,
    haystack: fold(`${title} ${hint}`),
    run,
  })
  const actions = [
    act('a.audit', t('palette.audit'), t('palette.auditHint'), RefreshCw, () => go('overview.panel', 'audit')),
    act('a.settings', t('palette.settings'), t('palette.settingsHint'), Settings, () => go(SETTINGS)),
    act('a.components', t('comp.title'), t('palette.componentsHint'), Package, () => go(SETTINGS)),
    act('a.theme', t('palette.theme'), t('palette.themeHint'), Moon, () => void toggleTheme()),
    act('a.undo', t('palette.undo'), t('palette.undoHint'), Undo2, () => go('tools.changes')),
    act('a.data', t('palette.data'), t('palette.dataHint'), FolderOpen, () => {
      if (app) void api('app.reveal', { target: app.dataDir }).catch(() => undefined)
    }),
  ]
  if (app && !app.elevated) {
    actions.unshift(act('a.admin', t('palette.unlock'), t('common.restartAsAdmin'), ShieldCheck, () => void elevate()))
  }
  const terms = TERMS.map((k): Item => {
    const title = termName(k)
    return { id: `g.${k}`, group: 'glossary', title, hint: termText(k), icon: BookOpen, haystack: fold(title) }
  })
  return [...screens, ...actions, ...terms]
}

/** Every typed word has to appear. A title that starts with the search comes first. */
export function rank(items: Item[], query: string): Item[] {
  const words = fold(query).split(/\s+/).filter(Boolean)
  if (!words.length) return items.filter((i) => i.group !== 'glossary')
  return items
    .map((i) => {
      if (!words.every((w) => i.haystack.includes(w))) return null
      const t = fold(i.title)
      const score = t.startsWith(words[0]!) ? 0 : t.includes(words[0]!) ? 1 : 2
      return { i, score: score + (i.group === 'glossary' ? 0.5 : 0) }
    })
    .filter((x) => x !== null)
    .sort((a, b) => a.score - b.score)
    .map((x) => x.i)
}

export function CommandPalette() {
  const open = useStore(paletteOpen)
  useEffect(() => {
    const f = (e: KeyboardEvent) => {
      if (e.ctrlKey && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'k') {
        e.preventDefault()
        paletteOpen.set((o) => !o)
      }
    }
    window.addEventListener('keydown', f)
    return () => window.removeEventListener('keydown', f)
  }, [])
  return open ? <Palette /> : null
}

const GROUPS = { screens: 'palette.screens', actions: 'palette.actions', glossary: 'palette.glossary' } as const

function Palette() {
  const { t } = useI18n()
  const box = useRef<HTMLDialogElement>(null)
  const list = useRef<HTMLDivElement>(null)
  const [query, setQuery] = useState('')
  const [index, setIndex] = useState(0)
  const items = useMemo(() => buildItems(t), [t])
  const found = useMemo(() => rank(items, query).slice(0, 40), [items, query])
  // Groups the results, keeping the order of relevance inside each group.
  const groups = useMemo(() => {
    const order: Item['group'][] = []
    for (const i of found) if (!order.includes(i.group)) order.push(i.group)
    return order.map((g) => ({ g, items: found.filter((i) => i.group === g) }))
  }, [found])
  const flat = useMemo(() => groups.flatMap((g) => g.items), [groups])

  const close = () => paletteOpen.set(false)
  const run = (i: Item | undefined) => {
    if (!i?.run) return
    close()
    i.run()
  }

  useEffect(() => {
    const el = box.current
    el?.showModal()
    return () => el?.close()
  }, [])
  useEffect(() => {
    list.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' })
  }, [index])

  return (
    <dialog
      ref={box}
      aria-label={t('palette.label')}
      onCancel={(e) => {
        e.preventDefault()
        close()
      }}
      onMouseDown={(e) => e.target === e.currentTarget && close()}
      className="animate-enter mx-auto mt-[9vh] w-[600px] max-w-[92vw] overflow-hidden rounded-xl border border-line-strong bg-raised p-0 text-ink shadow-pop backdrop:bg-black/40"
    >
      <div className="flex items-center gap-3 border-b border-line px-4">
        <Search size={16} className="text-mute" aria-hidden />
        <input
          autoFocus
          value={query}
          placeholder={t('palette.placeholder')}
          aria-label={t('common.search')}
          role="combobox"
          aria-expanded
          aria-controls="palette"
          spellCheck={false}
          onChange={(e) => {
            setQuery(e.target.value)
            setIndex(0)
          }}
          onKeyDown={(e) => {
            const n = flat.length
            if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
              e.preventDefault()
              if (n) setIndex((i) => (i + (e.key === 'ArrowDown' ? 1 : n - 1)) % n)
            } else if (e.key === 'Enter') {
              e.preventDefault()
              run(flat[index])
            }
          }}
          className="h-12 flex-1 bg-transparent text-[15px] outline-none placeholder:text-faint"
        />
        <kbd className="rounded-md border border-line px-1.5 py-px text-[11px] text-mute">Esc</kbd>
      </div>
      <div ref={list} id="palette" role="listbox" className="max-h-[52vh] overflow-y-auto p-2">
        {!flat.length && <div className="px-3 py-8 text-center text-mute">{t('palette.nothing', { query })}</div>}
        {groups.map(({ g, items: gi }) => (
          <div key={g} role="group" aria-label={t(GROUPS[g])} className="mb-1">
            <div className="px-3 pt-2 pb-1 text-[12px] text-mute">{t(GROUPS[g])}</div>
            {gi.map((i) => {
              const n = flat.indexOf(i)
              return (
                <div
                  key={i.id}
                  role="option"
                  aria-selected={n === index}
                  onPointerMove={() => setIndex(n)}
                  onClick={() => run(i)}
                  className={cn('flex items-center gap-3 rounded-lg px-3 py-2', n === index && 'bg-pill')}
                >
                  <i.icon size={16} strokeWidth={1.6} className="shrink-0 text-mute" aria-hidden />
                  <div className="min-w-0 flex-1">
                    <div className="truncate">{i.title}</div>
                    <div className={cn('text-[12.5px] text-mute', i.group !== 'glossary' && 'truncate')}>{i.hint}</div>
                  </div>
                </div>
              )
            })}
          </div>
        ))}
      </div>
    </dialog>
  )
}
