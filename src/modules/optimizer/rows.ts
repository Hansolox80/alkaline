import { fold } from '@/lib/format'
import type { TweakGroup, TweakPlanned, TweakRow } from '@/types/ipc'

export type Filter = 'all' | 'safe' | 'advanced'
export type ToolId = 'standby' | 'trim' | 'dns' | 'cards' | 'timer' | 'services' | 'integrity'

/** What each group has besides its switches. The order is the one of the screen. */
export const TOOLS: Record<TweakGroup, ToolId[]> = {
  graphics: [],
  processor: [],
  memory: ['standby', 'trim'],
  network: ['dns', 'cards'],
  input: ['timer'],
  privacy: ['integrity', 'services'],
}

const ADVANCED: ToolId[] = ['cards', 'services']

export interface Section {
  group: TweakGroup
  rows: TweakRow[]
  tools: ToolId[]
  /** Of the whole group, whatever the search shows. */
  on: number
  total: number
}

/** The recommended setting, or anything beyond how Windows comes, is in effect. */
export const isOn = (r: TweakRow) => r.value === 'on' || (r.choices.length > 2 && r.value !== null && r.value !== r.choices[0]!.id)

/** `words` gives what a tool is found by. */
export function sections(rows: TweakRow[], filter: Filter, text: string, words: (tool: ToolId) => string): Section[] {
  const search = fold(text.trim())
  const has = (...where: string[]) => !search || fold(where.join(' ')).includes(search)
  const fits = (level: Filter) => filter === 'all' || filter === level
  const all = (Object.keys(TOOLS) as TweakGroup[]).map((group) => {
    const own = rows.filter((r) => r.group === group)
    return {
      group,
      rows: own.filter((r) => fits(r.level) && has(r.title, r.detail, r.more, ...r.writes)),
      tools: TOOLS[group].filter((x) => fits(ADVANCED.includes(x) ? 'advanced' : 'safe') && has(words(x))),
      on: own.filter(isOn).length,
      total: own.length,
    }
  })
  return all.filter((s) => s.rows.length + s.tools.length > 0)
}

/** What a set of choices would do on this PC. */
export function split(plan: TweakPlanned[], elevated: boolean) {
  const changes = plan.filter((p) => p.lines.length > 0)
  const allowed = (p: TweakPlanned) => elevated || !p.needsAdmin
  return {
    todo: changes.filter(allowed),
    /** Changes something, but only in Full Mode. */
    locked: changes.filter((p) => !allowed(p)),
    /** Already like this. */
    done: plan.filter((p) => !p.lines.length && !p.reason),
    /** This PC doesn't have it. */
    out: plan.filter((p) => p.reason),
  }
}
