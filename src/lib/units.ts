import { createStore } from './store'

export type TempUnit = 'c' | 'f'
export type Currency = 'USD' | 'BRL' | 'EUR'

/** How the person wants numbers shown. Values travel in °C everywhere; only the text changes. */
export interface Units {
  temp: TempUnit
  currency: Currency
}

export const TEMP_UNITS = [
  { value: 'c', label: '°C' },
  { value: 'f', label: '°F' },
] as const

export const CURRENCIES = [
  { value: 'USD', label: 'USD $' },
  { value: 'BRL', label: 'BRL R$' },
  { value: 'EUR', label: 'EUR €' },
] as const

const boot = typeof window === 'undefined' ? undefined : window.__ALKALINE__?.units

export const unitsStore = createStore<Units>(boot ?? { temp: 'c', currency: 'USD' })

/** Notifies only when something changed: every screen is drawn again. */
export function applyUnits(next: Units): void {
  const now = unitsStore.get()
  if (now.temp !== next.temp || now.currency !== next.currency) unitsStore.set(next)
}

/** A temperature in the chosen unit. */
export const degrees = (c: number): number => (unitsStore.get().temp === 'f' ? c * 1.8 + 32 : c)
/** The way back, for values that the person types. */
export const celsius = (v: number): number => (unitsStore.get().temp === 'f' ? (v - 32) / 1.8 : v)
/** A difference between temperatures has no offset: 10 °C more is 18 °F more. */
export const degreesApart = (c: number): number => (unitsStore.get().temp === 'f' ? c * 1.8 : c)
export const currencySign = (): string => ({ USD: '$', BRL: 'R$', EUR: '€' })[unitsStore.get().currency]
export const tempUnit = (): '°C' | '°F' => (unitsStore.get().temp === 'f' ? '°F' : '°C')
