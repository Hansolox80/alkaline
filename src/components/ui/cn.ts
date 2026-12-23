/** Junta classes, ignorando valores vazios. */
export const cn = (...c: (string | false | null | undefined)[]) => c.filter(Boolean).join(' ')
