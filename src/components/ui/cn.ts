/** Joins classes, ignoring empty values. */
export const cn = (...c: (string | false | null | undefined)[]) => c.filter(Boolean).join(' ')
