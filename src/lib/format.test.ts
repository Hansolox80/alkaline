import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { loadLang } from '@/i18n'
import { gb, ago, apart, bits, clock, driverDate, duration, facts, fold, isoDate, list, mem, money, mts, num, plain, size, stamp, temp, tempShort, timer } from './format'
import { gap, metricText } from './measure'
import { applyUnits, celsius } from './units'

const at = (day: number, hour: number) => new Date(2026, 11, day, hour).getTime()

afterEach(async () => {
  await loadLang('en')
  applyUnits({ temp: 'c', currency: 'USD' })
})

it('facts share a line, without the ones that nobody knows', () => {
  expect(facts(['NVIDIA', null, false, '', 'Ampere (GA106)', '6 GB GDDR6'])).toBe('NVIDIA · Ampere (GA106) · 6\u00a0GB GDDR6')
  expect(facts([undefined])).toBe('')
})

describe('in English', () => {
  it('numbers', () => {
    expect(num(1234.5, 1)).toBe('1,234.5')
    expect(num(-0.01)).toBe('0')
    expect(num(2, 1, 0)).toBe('2')
    expect(money(0.2125)).toBe('$0.21')
  })
  it('sizes', () => {
    expect(mem(16 * 1024 ** 3)).toBe('16 GB')
    // Big numbers that change live keep the same width.
    expect([gb(11 * 1024 ** 3), gb(11.34 * 1024 ** 3)]).toEqual(['11.0', '11.3'])
    expect(size(1536)).toBe('1.5 KB')
    expect(size(0)).toBe('0 B')
    expect(bits(2.5e9)).toBe('2.5 Gb/s')
  })
  it('clocks and time', () => {
    expect(clock(5200)).toBe('5.20 GHz')
    expect(clock(800)).toBe('800 MHz')
    // It's part of the name of the memory: "DDR4-3200".
    expect(mts(3200)).toBe('3200 MT/s')
    expect(metricText({ value: 3200, unit: 'MT/s' })).toBe('3200 MT/s')
    expect(duration(90_061_000)).toBe('1 d 1 h')
    expect(timer(125)).toBe('02:05')
    expect(isoDate('2025-08-20')).toBe('Aug 20, 2025')
    expect(isoDate('old')).toBe('old')
    expect(driverDate(Date.UTC(2026, 11, 1))).toBe('Dec 1, 2026')
    expect(stamp(at(23, 15))).toBe('2026-12-23_15-00')
  })
  it('how long ago', () => {
    expect(ago(1000, 2000)).toBe('just now')
    expect(ago(1000, 1000 + 86_400_000)).toBe('yesterday')
    expect(ago(at(21, 20), at(23, 8))).toBe('2 days ago')
    expect(ago(at(19, 13), at(23, 8))).toBe('4 days ago')
  })
  it('lists', () => {
    expect(list(['CPU'])).toBe('CPU')
    expect(list(['CPU', 'RAM', 'GPU'])).toBe('CPU, RAM, and GPU')
  })
})

describe('in Portuguese', () => {
  beforeEach(async () => {
    await loadLang('pt-BR')
    applyUnits({ temp: 'c', currency: 'BRL' })
  })
  it('numbers and sizes', () => {
    expect(num(1234.5, 1)).toBe('1.234,5')
    expect(plain(money(0.2125))).toBe('R$ 0,21')
    expect(size(1536)).toBe('1,5 KB')
    expect(clock(5200)).toBe('5,20 GHz')
  })
  it('dates and lists', () => {
    expect(isoDate('2025-08-20')).toBe('20/08/2025')
    expect(driverDate(Date.UTC(2026, 11, 1))).toBe('01/12/2026')
    expect(ago(1000, 1000 + 86_400_000)).toBe('ontem')
    expect(ago(at(21, 20), at(23, 8))).toBe('há 2 dias')
    expect(list(['CPU', 'RAM', 'GPU'])).toBe('CPU, RAM e GPU')
  })
})

describe('temperature units', () => {
  it('shows °C as it came', () => {
    expect(temp(72.4)).toBe('72 °C')
    expect(plain(apart(10, 20))).toBe('10 to 20 °C')
  })
  it('converts readings to °F with the offset and differences without it', () => {
    applyUnits({ temp: 'f', currency: 'USD' })
    expect(temp(100)).toBe('212 °F')
    expect(tempShort(0)).toBe('32°F')
    expect(plain(apart(10, 20))).toBe('18 to 36 °F')
    expect(metricText({ value: 50, unit: '°C' })).toBe('122.0 °F')
    expect(gap(80, 90, '°C')).toBe('−18.0 °F')
    expect(celsius(212)).toBeCloseTo(100, 9)
  })
})

describe('difference between two numbers', () => {
  it('is the one that the person sees', () => {
    expect(gap(11.351, 11.349, 'GB')).toBe('+0.1 GB')
    expect(gap(11.34, 11.26, 'GB')).toBe('0.0 GB')
    expect(gap(78, 90, '°C')).toBe('−12.0 °C')
    expect(gap(41.4, 39.6, '%')).toBe('+1%')
    expect(gap(99.52, 101.3, '/s')).toBe('−1.5 /s')
    expect(gap(2, 2, '×')).toBe('0.0×')
  })
})

it('searches ignore accents and case', () => {
  expect(fold('Visão Geral')).toBe('visao geral')
  // Whoever searches types a common space.
  expect(fold('16\u00a0GB livres')).toBe('16 gb livres')
})

it('texts for other programs have only common spaces', () => {
  expect(plain('72\u00a0°C at 3:00\u202fPM')).toBe('72 °C at 3:00 PM')
})
