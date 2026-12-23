import { useCallback, useEffect, useRef, useState } from 'react'
import type { ApiError, Command, Commands, LabBoot } from '@/types/ipc'

declare global {
  interface Window {
    __ALKALINE__?: { theme: 'dark' | 'light'; tab: string; elevated: boolean; lab?: LabBoot }
    __TAURI_INTERNALS__?: unknown
  }
}

export class IpcError extends Error {
  readonly code: ApiError['code']
  constructor(e: ApiError) {
    super(e.message)
    this.code = e.code
  }
}

function toError(e: unknown): IpcError {
  if (e instanceof IpcError) return e
  if (e && typeof e === 'object' && 'message' in e) {
    const { code, message } = e as Partial<ApiError>
    return new IpcError({ code: code ?? 'error', message: String(message) })
  }
  return new IpcError({ code: 'error', message: String(e) })
}

type Transport = (cmd: string, args: unknown) => Promise<unknown>

async function tauriTransport(cmd: string, args: unknown): Promise<unknown> {
  const { invoke } = await import('@tauri-apps/api/core')
  return invoke('api', { cmd, args })
}

/** Só em desenvolvimento: fala com `alkaline.exe --devbridge` a partir de um navegador comum. */
const bridgeUrl = () => `http://127.0.0.1:${new URLSearchParams(location.search).get('bridge') ?? '7099'}`

async function bridgeTransport(cmd: string, args: unknown): Promise<unknown> {
  const r = await fetch(`${bridgeUrl()}/api`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ cmd, args: args ?? null }),
  })
  const body: unknown = await r.json()
  if (!r.ok) throw body
  return body
}

const useBridge = import.meta.env.VITE_BRIDGE === '1' && !window.__TAURI_INTERNALS__
const transport: Transport = useBridge ? bridgeTransport : tauriTransport

type ArgsOf<K extends Command> = Commands[K]['args']
type OptionalArgs<K extends Command> = void extends ArgsOf<K> ? [args?: ArgsOf<K>] : [args: ArgsOf<K>]

export async function api<K extends Command>(cmd: K, ...rest: OptionalArgs<K>): Promise<Commands[K]['res']> {
  try {
    return (await transport(cmd, rest[0] ?? null)) as Commands[K]['res']
  } catch (e) {
    throw toError(e)
  }
}

/** Imagem ao vivo gerada pelo backend. Vem como bytes puros: largura, altura e pixels RGBA. */
export async function liveFrame(source: 'bench' | 'overlay'): Promise<ImageData | null> {
  let raw: ArrayBuffer
  if (useBridge) raw = await (await fetch(`${bridgeUrl()}/frame/${source}`)).arrayBuffer()
  else raw = await (await import('@tauri-apps/api/core')).invoke<ArrayBuffer>('frame', { source })
  if (raw.byteLength < 8) return null
  const [w, h] = new Uint32Array(raw, 0, 2)
  return new ImageData(new Uint8ClampedArray(raw, 8), w!, h!)
}

/** Verdadeiro enquanto a janela está visível. Minimizada, tudo que consulta o backend pausa. */
export function useVisible(): boolean {
  const [v, set] = useState(() => !document.hidden)
  useEffect(() => {
    const f = () => set(!document.hidden)
    document.addEventListener('visibilitychange', f)
    return () => document.removeEventListener('visibilitychange', f)
  }, [])
  return v
}

export interface Query<T> {
  data: T | undefined
  error: IpcError | undefined
  loading: boolean
  /** Busca de novo agora. A promessa termina junto com a busca. */
  refresh: () => Promise<void>
}

/**
 * Consulta um comando ao montar e, se `every` for informado, repete nesse intervalo enquanto a janela
 * estiver visível. A próxima consulta só é agendada depois que a anterior termina.
 */
export function useApi<K extends Command>(
  cmd: K,
  args?: ArgsOf<K>,
  opts: { every?: number | undefined; enabled?: boolean } = {},
): Query<Commands[K]['res']> {
  const { every, enabled = true } = opts
  const [state, setState] = useState<{ data?: Commands[K]['res']; error?: IpcError; loading: boolean }>({ loading: enabled })
  const key = JSON.stringify(args ?? null)
  const visible = useVisible()
  const active = enabled && (visible || !every)
  const run = useRef(0)

  const fetchOnce = useCallback(async () => {
    const id = ++run.current
    try {
      const call = api as (c: K, a: unknown) => Promise<Commands[K]['res']>
      const data = await call(cmd, JSON.parse(key))
      if (id === run.current) setState({ data, loading: false })
    } catch (e) {
      // Mantém o último dado bom na tela junto com o erro.
      if (id === run.current) setState((s) => ({ ...s, error: toError(e), loading: false }))
    }
  }, [cmd, key])

  useEffect(() => {
    if (!active) return
    let timer: ReturnType<typeof setTimeout> | undefined
    let alive = true
    const loop = async () => {
      await fetchOnce()
      if (alive && every) timer = setTimeout(loop, every)
    }
    void loop()
    return () => {
      alive = false
      run.current++
      clearTimeout(timer)
    }
  }, [active, every, fetchOnce])

  return { data: state.data, error: state.error, loading: state.loading, refresh: fetchOnce }
}

export function errorText(e: unknown): string {
  return toError(e).message
}

export function errorCode(e: unknown): ApiError['code'] {
  return toError(e).code
}
