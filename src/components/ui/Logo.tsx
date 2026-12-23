/** Símbolo do alkaline: um cristal em traço fino. Mesmo desenho do ícone do aplicativo. */
export function Logo({ size = 24, stroke = 1.5 }: { size?: number; stroke?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={stroke}
      strokeLinejoin="round"
      strokeLinecap="round"
      aria-hidden
    >
      <rect x="2.5" y="2.5" width="19" height="19" rx="4.5" />
      <path d="M12 6.9 17.1 12 12 17.1 6.9 12Z" />
      <path d="m4 4 5.4 5.4M20 4l-5.4 5.4M4 20l5.4-5.4M20 20l-5.4-5.4" />
    </svg>
  )
}
