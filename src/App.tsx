import { Component, Suspense, useEffect, type ReactNode } from 'react'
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
import { loadApp, useApp } from '@/lib/app'
import { collectSoon } from '@/lib/memory'
import { useTab } from '@/lib/nav'
import { useTelemetryLoop } from '@/lib/telemetry'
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

export function App() {
  // Reading the language here draws the whole app again when it changes.
  useI18n()
  useTelemetryLoop()
  const app = useApp()
  const tab = useTab()
  const view = findTab(tab) ?? TABS[0]!

  useEffect(() => {
    void loadApp().catch(() => undefined)
  }, [])
  useEffect(collectSoon, [view.id])

  return (
    <div className="flex h-full flex-col">
      <TitleBar />
      <div className="flex min-h-0 flex-1">
        <Sidebar />
        <div className="flex min-w-0 flex-1 flex-col">
          <TabBar version={app?.brand.version} />
          <AdminBanner />
          {/* The key recreates the screen on every tab change, which guarantees that timers and queries are cleaned up. */}
          <main key={view.id} className="flex min-h-0 flex-1 flex-col overflow-y-auto">
            <Guard resetKey={view.id}>
              <Suspense fallback={<Loading />}>
                <view.view />
              </Suspense>
            </Guard>
          </main>
        </div>
      </div>
      <CommandPalette />
      <ConfirmHost />
      <Toasts />
      <TooltipHost />
    </div>
  )
}
