import type { CleanItem } from '@/types/ipc'

/** What the person clicked on. The rest follows the category: caches start checked, what doesn't come back doesn't. */
export type Touched = Readonly<Record<string, boolean>>

export const canClean = (i: CleanItem) => !i.needsAdmin && i.bytes > 0
export const isChosen = (i: CleanItem, touched: Touched) => canClean(i) && (touched[i.id] ?? !i.optional)
