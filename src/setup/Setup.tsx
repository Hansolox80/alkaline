import { useEffect, useRef, useState, type ComponentType } from 'react'
import { Button, cn } from '@/components/ui'
import { useI18n } from '@/i18n'
import { setConfig, useApp } from '@/lib/app'
import { go } from '@/lib/nav'
import { fadeTo, setupStore, STEPS } from '@/lib/setup'
import { useStore } from '@/lib/store'
import type { AppInfo } from '@/types/ipc'
import { Components, Finish, Look, Mode, Readings, Welcome } from './steps'

export interface StepProps {
  app: AppInfo
  audit: boolean
  onAudit: (v: boolean) => void
}

const VIEWS: ComponentType<StepProps>[] = [Welcome, Look, Readings, Mode, Components, Finish]
const MODE = VIEWS.indexOf(Mode) + 1

/** First-run Setup Wizard. It takes the place of the app, and every choice is saved the moment it is made. */
export default function Setup() {
  const app = useApp()
  return app && <Wizard app={app} />
}

function Wizard({ app }: { app: AppInfo }) {
  const { t } = useI18n()
  const step = Math.min(useStore(setupStore), STEPS)
  const [again] = useState(app.config.onboarding_completed)
  const [audit, setAudit] = useState(app.config.auditOnOpen)
  const body = useRef<HTMLDivElement>(null)
  const View = VIEWS[step - 1]!
  const last = step === STEPS

  const back = () => step > 1 && setupStore.set(step - 1)
  const leave = async (then?: () => void) => {
    await setConfig({ onboarding_completed: true, auditOnOpen: audit })
    fadeTo(() => {
      then?.()
      setupStore.set(0)
    })
  }
  const next = () => (last ? void leave(() => go('overview.panel', audit ? 'audit' : null)) : setupStore.set(step + 1))

  // Each step starts at the top, and a screen reader begins with its title.
  useEffect(() => {
    body.current?.scrollTo(0, 0)
    body.current?.querySelector<HTMLElement>('h1')?.focus({ preventScroll: true })
  }, [step])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || e.repeat || e.ctrlKey || e.altKey || e.metaKey || !(e.target instanceof Element)) return
      // A field confirms or drops what was typed, and a focused button answers to Enter by itself.
      if (e.target.closest('input:not([type="checkbox"])')) return
      if (e.key === 'Escape') back()
      else if (e.key === 'Enter' && !e.target.closest('button:not([role="radio"], [role="switch"])')) {
        e.preventDefault()
        next()
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  })

  return (
    <div className="flex min-h-0 flex-1 items-center justify-center p-6">
      <section className="card-surface flex h-[720px] max-h-full w-[860px] max-w-full flex-col overflow-hidden">
        <header className="flex shrink-0 items-center gap-6 px-10 pt-7">
          <div role="progressbar" aria-valuemin={1} aria-valuemax={STEPS} aria-valuenow={step} aria-valuetext={t('setup.step', { n: step, total: STEPS })} className="flex flex-1 gap-1.5">
            {VIEWS.map((_, i) => (
              <span key={i} className={cn('h-1 flex-1 rounded-full transition-colors duration-300', i < step ? 'bg-fill-2' : 'bg-track')} />
            ))}
          </div>
          <span className="num text-[13px] text-mute">{t('setup.step', { n: step, total: STEPS })}</span>
        </header>

        {/* The scroll bar has its room even when it isn't there, so that every step ends where the buttons do. */}
        <div ref={body} className="min-h-0 flex-1 overflow-y-auto py-7 pr-[30px] pl-10 [scrollbar-gutter:stable]">
          <div key={step} className="animate-enter flex min-h-full flex-col">
            <View app={app} audit={audit} onAudit={setAudit} />
          </div>
        </div>

        <footer className="flex shrink-0 items-center gap-2 border-t border-line px-10 py-5">
          {(again || !last) && (
            <Button variant="ghost" className="flush-left" onClick={() => void leave()}>
              {again ? t('setup.leave') : t('setup.skip')}
            </Button>
          )}
          <span className="flex-1" />
          {step > 1 && <Button onClick={back}>{t('setup.back')}</Button>}
          <Button variant="primary" onClick={next}>
            {last ? t('setup.launch') : step === MODE && !app.elevated ? t('setup.stay') : t('setup.next')}
          </Button>
        </footer>
      </section>
    </div>
  )
}
