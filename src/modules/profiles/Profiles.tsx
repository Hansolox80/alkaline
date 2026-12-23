import { FileSearch, Pencil, Plus, SlidersHorizontal, Trash2, Zap } from 'lucide-react'
import { useEffect, useMemo, useState } from 'react'
import { ask, Badge, Button, Card, Checkbox, cn, Empty, IconButton, Loading, Modal, Note, Page, Resolve, SearchInput, Select, SettingRow, TextInput, Toggle } from '@/components/ui'
import { dateTime, fold, mem, time } from '@/lib/format'
import { api, errorText, useApi } from '@/lib/ipc'
import { intentStore } from '@/lib/nav'
import { useApp } from '@/lib/app'
import { toast } from '@/lib/toast'
import type { GameProfile, GpuPreset, ProfilesStatus, RunningApp } from '@/types/ipc'
import { PRESETS } from '../tuning/presets'

const BLANK: GameProfile = { id: 0, name: '', exe: '', enabled: true, power: null, close: [], reopen: true, overlay: false, gpu: null, fanCurve: null, rgb: null }

/** Pedido vindo de "Jogos e saves": criar um perfil para aquele jogo. */
function fromIntent(): { name: string; game: string } | null {
  const raw = intentStore.get()
  if (!raw?.startsWith('{')) return null
  try {
    return JSON.parse(raw) as { name: string; game: string }
  } catch {
    return null
  }
}

export default function ProfilesPage() {
  const q = useApi('profiles.status', undefined, { every: 2000 })
  const { refresh } = q
  const [asked] = useState(fromIntent)
  const [editing, setEditing] = useState<GameProfile | null>(null)
  useEffect(() => {
    intentStore.set(null)
    if (!asked) return
    let alive = true
    // Sugere o maior executável do jogo, que quase sempre é ele mesmo.
    api('library.detail', { id: asked.game })
      .then((d) => alive && setEditing({ ...BLANK, name: asked.name, exe: d.executables[0] ?? '' }))
      .catch(() => alive && setEditing({ ...BLANK, name: asked.name }))
    return () => {
      alive = false
    }
  }, [asked])

  const save = async (p: GameProfile): Promise<boolean> => {
    try {
      await api('profiles.save', p)
      await refresh()
      return true
    } catch (e) {
      toast.error(errorText(e))
      return false
    }
  }
  const remove = async (p: GameProfile) => {
    if (!(await ask({ title: `Apagar o perfil de ${p.name}?`, body: 'Se ele estiver em uso, o que mudou é devolvido antes.', confirm: 'Apagar', danger: true }))) return
    await api('profiles.delete', { id: p.id }).catch((e: unknown) => toast.error(errorText(e)))
    await refresh()
  }
  const create = (
    <Button variant="primary" icon={Plus} onClick={() => setEditing(BLANK)}>
      Novo perfil
    </Button>
  )
  return (
    <Page title="Perfis automáticos" subtitle="Ajusta o PC quando um jogo abre e devolve tudo quando ele fecha" action={q.data?.profiles.length ? create : undefined}>
      <Resolve q={q}>
        {(d) => (
          <>
            {d.active && <Active d={d} />}
            {d.profiles.length === 0 ? (
              <Card>
                <Empty icon={SlidersHorizontal} title="Nenhum perfil ainda" action={create}>
                  Um perfil pode trocar o plano de energia, limitar a placa de vídeo, mudar as luzes, ligar o overlay e fechar programas pesados enquanto o jogo estiver aberto.
                </Empty>
              </Card>
            ) : (
              <Card>
                <ul className="flex flex-col">
                  {d.profiles.map((p) => (
                    <li key={p.id} className="flex items-center gap-4 border-b border-line-soft py-3.5 first:pt-0 last:border-0 last:pb-0">
                      <Toggle label={`Perfil de ${p.name}`} checked={p.enabled} onChange={(enabled) => void save({ ...p, enabled })} />
                      <div className={cn('min-w-0 flex-1', !p.enabled && 'opacity-55')}>
                        <div className="flex items-center gap-2.5">
                          <span className="truncate font-medium">{p.name}</span>
                          {d.active?.profile === p.id && <Badge tone="ok">Em uso</Badge>}
                        </div>
                        <div className="truncate text-[13px] text-mute" data-tip={p.exe}>
                          {summary(p, d)}
                        </div>
                      </div>
                      <IconButton icon={Pencil} label={`Editar ${p.name}`} onClick={() => setEditing(p)} />
                      <IconButton icon={Trash2} label={`Apagar ${p.name}`} onClick={() => void remove(p)} />
                    </li>
                  ))}
                </ul>
              </Card>
            )}
            {d.log.length > 0 && (
              <Card title="Histórico">
                <ul className="flex max-h-[260px] flex-col overflow-auto">
                  {d.log.map((e, i) => (
                    <li key={`${e.ts}-${i}`} className="flex gap-4 border-b border-line-soft py-2 text-[13px] last:border-0">
                      <span className="num w-32 shrink-0 text-mute">{dateTime(e.ts)}</span>
                      <span className="w-44 shrink-0 truncate font-medium">{e.profile}</span>
                      <span className="min-w-0 text-mute">{e.text}</span>
                    </li>
                  ))}
                </ul>
              </Card>
            )}
            {editing && <Editor key={editing.id} initial={editing} d={d} onClose={() => setEditing(null)} onSave={save} />}
          </>
        )}
      </Resolve>
    </Page>
  )
}

function Active({ d }: { d: ProfilesStatus }) {
  const a = d.active!
  return (
    <Note icon={Zap}>
      O perfil de <span className="font-medium text-ink">{a.name}</span> está em uso desde {time(a.since)}. Ao fechar o jogo, tudo volta como estava.
    </Note>
  )
}

function summary(p: GameProfile, d: ProfilesStatus): string {
  const plan = p.power && (d.plans.find((x) => x.guid === p.power)?.name ?? 'plano que não existe mais')
  const curve = p.fanCurve !== null && (d.curves.find((x) => x.id === p.fanCurve)?.name ?? 'apagada')
  const lights = p.rgb !== null && (d.lights.find((x) => x.id === p.rgb)?.name ?? 'apagada')
  const parts = [plan && `plano ${plan}`, p.gpu && `GPU no nível ${PRESETS[p.gpu].label.toLowerCase()}`, curve && `ventoinhas na curva ${curve}`, lights && `luzes na predefinição ${lights}`, p.overlay && 'liga o overlay', p.close.length > 0 && `fecha ${p.close.map((x) => x.split('\\').pop()!.replace(/\.exe$/i, '')).join(', ')}`].filter(Boolean)
  const text = parts.join(', ')
  return text ? text.charAt(0).toUpperCase() + text.slice(1) : 'Nenhum ajuste escolhido'
}

function Editor({ initial, d, onClose, onSave }: { initial: GameProfile; d: ProfilesStatus; onClose: () => void; onSave: (p: GameProfile) => Promise<boolean> }) {
  const elevated = useApp()?.elevated ?? false
  const [p, setP] = useState(initial)
  const [busy, setBusy] = useState(false)
  const set = (patch: Partial<GameProfile>) => setP((v) => ({ ...v, ...patch }))
  const games = useApi('library.list', undefined, { enabled: initial.id === 0 })
  const apps = useApi('profiles.apps')
  const pick = async () => {
    try {
      const exe = await api('profiles.pickExe')
      if (exe) set({ exe, ...(p.name.trim() ? {} : { name: exe.split('\\').pop()!.replace(/\.exe$/i, '') }) })
    } catch (e) {
      toast.error(errorText(e))
    }
  }
  const fromGame = async (id: string) => {
    const g = games.data?.find((x) => x.id === id)
    if (!g) return
    try {
      const x = await api('library.detail', { id })
      set({ name: g.name, exe: x.executables[0] ?? '' })
      if (!x.executables.length) toast.info('Não foi possível reconhecer o programa deste jogo. Escolha o arquivo .exe.')
    } catch (e) {
      toast.error(errorText(e))
    }
  }
  const admin = elevated ? undefined : 'Só age com o alkaline aberto em modo completo.'
  const submit = async () => {
    setBusy(true)
    const ok = await onSave(p)
    setBusy(false)
    if (ok) onClose()
  }
  return (
    <Modal
      title={initial.id ? `Perfil de ${initial.name}` : 'Novo perfil'}
      width={620}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancelar</Button>
          <Button variant="primary" busy={busy} disabled={!p.name.trim() || !p.exe.trim()} onClick={() => void submit()}>
            Salvar
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3 pt-2 text-ink">
        {d.active?.profile === initial.id && <Note>O jogo está aberto. O que você mudar aqui vale na próxima vez que ele abrir.</Note>}
        {initial.id === 0 && (games.data?.length ?? 0) > 0 && (
          <Select
            label="Jogo instalado"
            className="w-full"
            value=""
            onChange={(id) => void fromGame(id)}
            options={[{ value: '', label: 'Escolher um jogo instalado' }, ...[...games.data!].sort((a, b) => a.name.localeCompare(b.name)).map((g) => ({ value: g.id, label: g.name }))]}
          />
        )}
        <TextInput className="w-full" aria-label="Nome do perfil" placeholder="Nome" maxLength={80} value={p.name} onChange={(e) => set({ name: e.target.value })} />
        <div className="flex gap-2">
          <TextInput className="min-w-0 flex-1" aria-label="Executável do jogo" placeholder="Executável do jogo (.exe)" value={p.exe} onChange={(e) => set({ exe: e.target.value })} />
          <Button icon={FileSearch} onClick={() => void pick()}>
            Procurar
          </Button>
        </div>
        <div className="mt-2">
          <SettingRow title="Plano de energia">
            <Select className="w-56" label="Plano de energia" value={p.power ?? ''} onChange={(v) => set({ power: v || null })} options={[{ value: '', label: 'Não mudar' }, ...d.plans.map((x) => ({ value: x.guid, label: x.name }))]} />
          </SettingRow>
          <SettingRow title="Limite da placa de vídeo" hint={admin}>
            <Select
              className="w-56"
              label="Limite da placa de vídeo"
              value={p.gpu ?? ''}
              onChange={(v) => set({ gpu: (v || null) as GpuPreset | null })}
              options={[{ value: '', label: 'Não mudar' }, ...(Object.keys(PRESETS) as GpuPreset[]).map((x) => ({ value: x as string, label: PRESETS[x].label }))]}
            />
          </SettingRow>
          {d.curves.length > 0 && (
            <SettingRow title="Curva das ventoinhas" hint={admin}>
              <Select className="w-56" label="Curva das ventoinhas" value={p.fanCurve ?? 0} onChange={(v) => set({ fanCurve: v || null })} options={[{ value: 0, label: 'Não mudar' }, ...d.curves.map((x) => ({ value: x.id, label: x.name }))]} />
            </SettingRow>
          )}
          <SettingRow title="Iluminação RGB" hint={d.lights.length ? undefined : 'Salve uma predefinição na tela RGB para escolher aqui.'}>
            <Select
              className="w-56"
              label="Iluminação RGB"
              disabled={!d.lights.length}
              value={p.rgb ?? 0}
              onChange={(v) => set({ rgb: v || null })}
              options={[{ value: 0, label: 'Não mudar' }, ...d.lights.map((x) => ({ value: x.id, label: x.name })), ...(p.rgb !== null && !d.lights.some((x) => x.id === p.rgb) ? [{ value: p.rgb, label: 'Predefinição apagada' }] : [])]}
            />
          </SettingRow>
          <SettingRow title="Overlay" hint="Liga com o jogo e desliga no fim.">
            <Toggle label="Ligar o overlay" checked={p.overlay} onChange={(overlay) => set({ overlay })} />
          </SettingRow>
          <SettingRow title="Reabrir programas no fim" hint="Vale para os programas fechados abaixo.">
            <Toggle label="Reabrir programas no fim" checked={p.reopen} disabled={!p.close.length} onChange={(reopen) => set({ reopen })} />
          </SettingRow>
        </div>
        <CloseList chosen={p.close} apps={apps.data} error={apps.error} onChange={(close) => set({ close })} />
      </div>
    </Modal>
  )
}

const nameOf = (exe: string) => exe.split('\\').pop()!.toLowerCase()

function CloseList({ chosen, apps, error, onChange }: { chosen: string[]; apps: RunningApp[] | undefined; error: unknown; onChange: (v: string[]) => void }) {
  const [text, setText] = useState('')
  // Os escolhidos aparecem mesmo quando não estão abertos agora.
  const rows = useMemo(() => {
    const list = apps ?? []
    const missing = chosen.filter((c) => !list.some((a) => nameOf(a.exe) === nameOf(c))).map((exe): RunningApp => ({ exe, title: exe.replace(/\.exe$/i, ''), path: '', memory: 0, processes: 0, window: false }))
    const t = fold(text.trim())
    return [...missing, ...list].filter((a) => fold(`${a.title} ${a.exe}`).includes(t))
  }, [apps, chosen, text])
  const on = (exe: string) => chosen.some((c) => nameOf(c) === nameOf(exe))
  const flip = (exe: string, v: boolean) => onChange(v ? [...chosen, exe] : chosen.filter((c) => nameOf(c) !== nameOf(exe)))
  return (
    <section>
      <div className="mb-2 flex items-end justify-between gap-4">
        <div>
          <h3 className="font-medium">Fechar enquanto joga</h3>
          <p className="text-[13px] text-mute">O pedido é o mesmo do botão X. Programas com algo a salvar continuam abertos.</p>
        </div>
        <SearchInput className="w-52 shrink-0" value={text} onChange={setText} placeholder="Buscar programa" />
      </div>
      {error ? (
        <Note tone="warn">{errorText(error)}</Note>
      ) : !apps ? (
        <Loading />
      ) : (
        <ul className="max-h-[220px] overflow-auto rounded-lg border border-line">
          {rows.map((a) => (
            <li key={a.exe}>
              <label className="flex items-center gap-3 border-b border-line-soft px-3 py-2 hover:bg-pill-hover">
                <Checkbox label={a.title} checked={on(a.exe)} onChange={(v) => flip(a.exe, v)} />
                <span className="min-w-0 flex-1 truncate" data-tip={a.path || undefined}>
                  {a.title} <span className="text-[12.5px] text-mute">{a.exe}</span>
                </span>
                <span className="num shrink-0 text-[13px] text-mute">{a.processes ? mem(a.memory) : 'fechado agora'}</span>
              </label>
            </li>
          ))}
          {rows.length === 0 && <li className="px-3 py-4 text-center text-[13px] text-mute">Nenhum programa com este nome.</li>}
        </ul>
      )}
    </section>
  )
}
