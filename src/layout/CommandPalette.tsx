import { BookOpen, FolderOpen, Moon, RefreshCw, Search, ShieldCheck, Undo2, type LucideIcon } from 'lucide-react'
import { useEffect, useMemo, useRef, useState } from 'react'
import { cn } from '@/components/ui'
import { appStore, toggleTheme } from '@/lib/app'
import { fold } from '@/lib/format'
import { GLOSSARY } from '@/lib/glossary'
import { api } from '@/lib/ipc'
import { elevate, go } from '@/lib/nav'
import { createStore, useStore } from '@/lib/store'
import { PILLARS } from '@/modules/registry'

export const paletteOpen = createStore(false)

interface Item {
  id: string
  group: 'Telas' | 'Ações' | 'Glossário'
  title: string
  hint: string
  icon: LucideIcon
  haystack: string
  run?: () => void
}

function buildItems(): Item[] {
  const app = appStore.get()
  const screens = PILLARS.flatMap((p) =>
    p.tabs.map((t): Item => ({
      id: t.id,
      group: 'Telas',
      title: t.title,
      hint: t.about,
      icon: t.icon,
      haystack: fold(`${t.title} ${p.title} ${t.about} ${t.words ?? ''}`),
      run: () => go(t.id),
    })),
  )
  const act = (id: string, title: string, hint: string, icon: LucideIcon, run: () => void): Item => ({
    id,
    group: 'Ações',
    title,
    hint,
    icon,
    haystack: fold(`${title} ${hint}`),
    run,
  })
  const actions = [
    act('a.audit', 'Refazer auditoria de saúde', 'Verifica o PC de novo', RefreshCw, () => go('overview.panel', 'audit')),
    act('a.theme', 'Alternar tema claro ou escuro', 'Aparência', Moon, () => void toggleTheme()),
    act('a.undo', 'Restaurar estado original', 'Desfaz o que o alkaline alterou', Undo2, () => go('tools.changes')),
    act('a.data', 'Abrir pasta de dados', 'Configurações e registros do alkaline', FolderOpen, () => {
      if (app) void api('app.reveal', { target: app.dataDir }).catch(() => undefined)
    }),
  ]
  if (app && !app.elevated) {
    actions.unshift(act('a.admin', 'Desbloquear modo completo', 'Reiniciar como Admin', ShieldCheck, () => void elevate()))
  }
  const terms = Object.entries(GLOSSARY).map(([k, v]): Item => ({
    id: `g.${k}`,
    group: 'Glossário',
    title: k,
    hint: v,
    icon: BookOpen,
    haystack: fold(k),
  }))
  return [...screens, ...actions, ...terms]
}

/** Cada palavra digitada precisa aparecer. Título que começa com a busca vem primeiro. */
export function rank(items: Item[], query: string): Item[] {
  const words = fold(query).split(/\s+/).filter(Boolean)
  if (!words.length) return items.filter((i) => i.group !== 'Glossário')
  return items
    .map((i) => {
      if (!words.every((w) => i.haystack.includes(w))) return null
      const t = fold(i.title)
      const score = t.startsWith(words[0]!) ? 0 : t.includes(words[0]!) ? 1 : 2
      return { i, score: score + (i.group === 'Glossário' ? 0.5 : 0) }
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

function Palette() {
  const box = useRef<HTMLDialogElement>(null)
  const list = useRef<HTMLDivElement>(null)
  const [query, setQuery] = useState('')
  const [index, setIndex] = useState(0)
  const items = useMemo(buildItems, [])
  const found = useMemo(() => rank(items, query).slice(0, 40), [items, query])
  // Agrupa preservando a ordem de relevância dentro de cada grupo.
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
      aria-label="Buscar ferramentas"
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
          placeholder="Buscar ferramentas, ações ou siglas..."
          aria-label="Buscar"
          role="combobox"
          aria-expanded
          aria-controls="paleta"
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
      <div ref={list} id="paleta" role="listbox" className="max-h-[52vh] overflow-y-auto p-2">
        {!flat.length && <div className="px-3 py-8 text-center text-mute">Nada encontrado para “{query}”.</div>}
        {groups.map(({ g, items: gi }) => (
          <div key={g} role="group" aria-label={g} className="mb-1">
            <div className="px-3 pt-2 pb-1 text-[12px] text-mute">{g}</div>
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
                    <div className={cn('text-[12.5px] text-mute', i.group !== 'Glossário' && 'truncate')}>{i.hint}</div>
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
