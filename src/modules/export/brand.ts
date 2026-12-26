const KNOWN: Record<string, string> = { ASUSTeK: 'ASUS', 'Micro-Star': 'MSI' }

/** The maker as people call it: "ASUSTeK COMPUTER INC." would leave no room for the model on the card. */
export function brandOf(maker: string | null): string | null {
  const name = maker?.replace(/[\s,]+(computer|international|technology|electronics|corporation|corp|group|inc|co|ltd)\b.*$/i, '')
  return name ? (KNOWN[name] ?? name) : null
}
