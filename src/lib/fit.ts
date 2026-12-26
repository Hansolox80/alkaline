/**
 * Which items fit side by side, by their widths. When not all do, `more` is the room of the button that keeps the others.
 * The chosen one always shows.
 */
export function fitting(widths: readonly number[], chosen: number, room: number, gap: number, more: number): number[] {
  const all = widths.map((_, i) => i)
  const width = (list: number[]) => list.reduce((sum, i) => sum + widths[i]! + gap, -gap)
  if (width(all) <= room) return all
  let first = all.length
  const shown = () => all.filter((i) => i < first || i === chosen)
  while (first > 0 && width(shown()) + gap + more > room) first--
  return shown()
}
