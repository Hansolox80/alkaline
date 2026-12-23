import { lazy, Suspense, type ComponentType, type LazyExoticComponent } from 'react'
import type { LabBoot } from '@/types/ipc'

const VIEWS: Record<LabBoot['view'], LazyExoticComponent<ComponentType<{ options: unknown }>>> = {
  monitor: lazy(() => import('./MonitorLab')),
  stress: lazy(() => import('./StressScene')),
  bench: lazy(() => import('./BenchScene')),
}

/** Separate window with the GPU on: monitor tests and 3D scenes. */
export function Lab({ boot }: { boot: LabBoot }) {
  const View = VIEWS[boot.view]
  return (
    <Suspense fallback={null}>
      <View options={boot.options} />
    </Suspense>
  )
}
