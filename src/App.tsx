import { Component, lazy, Suspense, useEffect, type ReactNode } from 'react'
import { Button, Empty, Loading } from '@/components/ui'
import { ConfirmHost } from '@/components/ui/Modal'
import { Toasts } from '@/components/ui/Toasts'
import { TooltipHost } from '@/components/ui/Tooltip'
import { t, useI18n } from '@/i18n'
import { AdminBanner } from '@/layout/AdminBanner'
import { CommandPalette } from '@/layout/CommandPalette'
import { Sidebar } from '@/layout/Sidebar'
import { TabBar } from '@/layout/TabBar'
import { TitleBar } from '@/layout/TitleBar'
import { useAiWarnings } from '@/lib/aiwatch'
import { loadApp, useApp } from '@/lib/app'
import { collectSoon } from '@/lib/memory'
import { useTab } from '@/lib/nav'
import { setupStore } from '@/lib/setup'
import { useStore } from '@/lib/store'
import { useTelemetryLoop } from '@/lib/telemetry'
import { toast } from '@/lib/toast'
import { TABS, findTab } from '@/modules/registry'

/** An error in one screen doesn't take down the rest of the app. */
class Guard extends Component<{ children: ReactNode; resetKey: string }, { error: Error | null }> {
  override state: { error: Error | null } = { error: null }
  static getDerivedStateFromError(error: Error) {
    return { error }
  }
  override componentDidUpdate(prev: { resetKey: string }) {
    if (prev.resetKey !== this.props.resetKey && this.state.error) this.setState({ error: null })
  }
  override render() {
    if (!this.state.error) return this.props.children
    return (
      <Empty title={t('state.screenError')} action={<Button onClick={() => this.setState({ error: null })}>{t('common.tryAgain')}</Button>}>
        {this.state.error.message}
      </Empty>
    )
  }
}

const Setup = lazy(() => import('@/setup/Setup'))

export function App() {
  // Reading the language here draws the whole app again when it changes.
  useI18n()
  const setup = useStore(setupStore) > 0

  useEffect(() => {
    void loadApp().catch(() => undefined)
  }, [])

  return (
    <div className="flex h-full flex-col">
      <TitleBar plain={setup} />
      {setup ? (
        <Suspense>
          <Setup />
        </Suspense>
      ) : (
        <Screens />
      )}
      <ConfirmHost />
      <Toasts />
      <TooltipHost />
    </div>
  )
}

/** Everything below the title bar. It isn't there during the setup: no reading and no check runs behind it. */
function Screens() {
  useTelemetryLoop()
  useAiWarnings()
  const app = useApp()
  const tab = useTab()
  const view = findTab(tab) ?? TABS[0]!
  useEffect(collectSoon, [view.id])
  useEffect(() => {
    const boot = window.__ALKALINE__
    if (!boot?.declined) return
    boot.declined = false
    toast.info(t('titlebar.declined'))
  }, [])
  return (
    <>
      <div className="flex min-h-0 flex-1">
        <Sidebar />
        <div className="flex min-w-0 flex-1 flex-col">
          <TabBar brand={app?.brand} />
          <AdminBanner />
          {/*
           * The key recreates the screen on every tab change, which guarantees that timers and queries are cleaned up.
           * `relative` keeps the texts for screen readers inside: from outside, the keyboard would scroll the whole window.
           * The room of the scroll bar is always there, on both sides: nothing moves between a long screen and a short one.
           */}
          <main key={view.id} className="relative flex min-h-0 flex-1 flex-col overflow-y-auto [scrollbar-gutter:stable_both-edges]">
            <Guard resetKey={view.id}>
              <Suspense fallback={<Loading />}>
                <view.view />
              </Suspense>
            </Guard>
          </main>
        </div>
      </div>
      <CommandPalette />
    </>
  )
}
