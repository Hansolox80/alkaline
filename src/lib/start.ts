import type { Autostart } from '@/types/ipc'

/** Does Windows open this copy when it starts? With another one installed, that is the one that it opens. */
export const opensThis = (s: Autostart | undefined) => s !== undefined && s.mode !== 'off' && s.other === null
