import { ChevronLeft, ChevronRight, Grid3x3, X } from 'lucide-react'
import { useCallback, useEffect, useRef, useState, type ComponentType } from 'react'
import { IconButton, Segmented } from '@/components/ui'
import { TooltipHost } from '@/components/ui/Tooltip'
import { closeLab } from '@/lib/lab'
import type { LabBoot } from '@/types/ipc'
import { Contrast, Gradient } from './patterns'
import { Motion, SPEEDS } from './Motion'

type TestId = 'pixels' | 'uniformity' | 'gradient' | 'contrast' | 'motion'

interface TestDef {
  label: string
  help: string
  /** Quantas variações as setas percorrem. */
  steps: number
  name: (i: number) => string
  view: ComponentType<{ step: number; grid: boolean }>
}

const COLORS: [name: string, css: string][] = [
  ['Preto', '#000000'],
  ['Branco', '#ffffff'],
  ['Vermelho', '#ff0000'],
  ['Verde', '#00ff00'],
  ['Azul', '#0000ff'],
  ['Ciano', '#00ffff'],
  ['Magenta', '#ff00ff'],
  ['Amarelo', '#ffff00'],
  ['Cinza', '#808080'],
]
const GRAYS = [5, 10, 20, 35, 50, 75, 100]

const TESTS: Record<TestId, TestDef> = {
  pixels: {
    label: 'Pixels',
    help: 'Procure pontos de cor diferente do fundo. Percorra todas as cores.',
    steps: COLORS.length,
    name: (i) => COLORS[i]![0],
    view: ({ step }) => <div className="h-full" style={{ background: COLORS[step]![1] }} />,
  },
  uniformity: {
    label: 'Uniformidade',
    help: 'O cinza deve ser igual em toda a tela. Cantos claros ou manchas são vazamento de luz.',
    steps: GRAYS.length,
    name: (i) => `Cinza ${GRAYS[i]}%`,
    view: ({ step, grid }) => {
      const v = Math.round((GRAYS[step]! / 100) * 255)
      return (
        <div className="relative h-full" style={{ background: `rgb(${v} ${v} ${v})` }}>
          {grid && (
            <div className="absolute inset-0 grid grid-cols-5 grid-rows-3">
              {Array.from({ length: 15 }, (_, i) => (
                <span key={i} style={{ border: `1px solid ${v > 110 ? 'rgb(0 0 0 / .25)' : 'rgb(255 255 255 / .2)'}` }} />
              ))}
            </div>
          )}
        </div>
      )
    },
  },
  gradient: {
    label: 'Degradê',
    help: 'As faixas devem mudar de tom suavemente. Degraus visíveis indicam poucas cores (6 bits) ou ajuste errado.',
    steps: 2,
    name: (i) => (i === 0 ? 'Suave' : 'Em 32 tons'),
    view: Gradient,
  },
  contrast: {
    label: 'Contraste',
    help: 'Você deve distinguir todos os quadrados do fundo. Se os primeiros somem, ajuste brilho e contraste do monitor.',
    steps: 2,
    name: (i) => (i === 0 ? 'Tons escuros' : 'Tons claros'),
    view: Contrast,
  },
  motion: {
    label: 'Movimento',
    help: 'Siga o bloco com os olhos. Rastros atrás dele são ghosting; bordas dobradas indicam taxa baixa.',
    steps: SPEEDS.length,
    name: (i) => `${SPEEDS[i]} px/s`,
    view: Motion,
  },
}
const IDS = Object.keys(TESTS) as TestId[]

/** Janela de testes de monitor: uma imagem por vez, em tela cheia, com controles que somem sozinhos. */
export function Lab(_: { boot: LabBoot }) {
  const [id, setId] = useState<TestId>('pixels')
  const [step, setStep] = useState(0)
  const [grid, setGrid] = useState(false)
  const [awake, setAwake] = useState(true)
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined)
  const test = TESTS[id]

  const poke = useCallback(() => {
    setAwake(true)
    clearTimeout(timer.current)
    timer.current = setTimeout(() => setAwake(false), 3000)
  }, [])
  const move = useCallback((d: number) => setStep((s) => (s + d + test.steps) % test.steps), [test.steps])
  const choose = (t: TestId) => {
    setId(t)
    setStep(t === 'motion' ? 1 : 0)
  }

  useEffect(() => {
    poke()
    return () => clearTimeout(timer.current)
  }, [poke, id])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') void closeLab()
      else if (e.key === 'ArrowRight' || e.key === ' ') move(1)
      else if (e.key === 'ArrowLeft') move(-1)
      else if (e.key.toLowerCase() === 'g') setGrid((g) => !g)
      else {
        const n = Number(e.key)
        if (n >= 1 && n <= IDS.length) choose(IDS[n - 1]!)
        else return
      }
      e.preventDefault()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [move])

  return (
    <div className="relative h-full overflow-hidden bg-black" style={{ cursor: awake ? 'default' : 'none' }} onPointerMove={poke}>
      <div className="h-full" onClick={() => move(1)}>
        <test.view step={step} grid={grid} />
      </div>
      <div
        className={`absolute bottom-8 left-1/2 flex w-[min(880px,94vw)] -translate-x-1/2 flex-col gap-3 rounded-xl border border-line-strong bg-raised px-5 py-4 shadow-pop transition-opacity duration-200 ${awake ? 'opacity-100' : 'pointer-events-none opacity-0'}`}
      >
        <div className="flex items-center gap-4">
          <Segmented label="Teste" options={IDS.map((t) => ({ value: t, label: TESTS[t].label }))} value={id} onChange={choose} />
          <div className="ml-auto flex items-center gap-1">
            {id === 'uniformity' && <IconButton icon={Grid3x3} label="Mostrar grade (G)" onClick={() => setGrid((g) => !g)} className={grid ? 'bg-pill text-ink' : ''} />}
            <IconButton icon={ChevronLeft} label="Anterior" onClick={() => move(-1)} />
            <span className="num w-28 text-center text-[13px]">{test.name(step)}</span>
            <IconButton icon={ChevronRight} label="Próximo" onClick={() => move(1)} />
            <span className="mx-2 h-5 w-px bg-line-strong" />
            <IconButton icon={X} label="Sair (Esc)" onClick={() => void closeLab()} />
          </div>
        </div>
        <p className="text-[13px] text-mute">{test.help}</p>
      </div>
      <TooltipHost />
    </div>
  )
}
