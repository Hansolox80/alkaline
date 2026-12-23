import { describe, expect, it } from 'vitest'
import { ago, bits, clock, driverDate, duration, fold, isoDate, mem, money, num, size, timer } from './format'

// O Intl usa espaço inseparável entre "R$" e o número.
const plain = (s: string) => s.replace(/\u00a0/g, ' ')

describe('formatação em português', () => {
  it('números', () => {
    expect(num(1234.5, 1)).toBe('1.234,5')
    expect(num(-0.01)).toBe('0')
    expect(num(2, 1, 0)).toBe('2')
    expect(plain(money(0.2125))).toBe('R$ 0,21')
  })
  it('tamanhos', () => {
    expect(mem(16 * 1024 ** 3)).toBe('16 GB')
    expect(size(1536)).toBe('1,5 KB')
    expect(size(0)).toBe('0 B')
    expect(bits(2.5e9)).toBe('2,5 Gb/s')
  })
  it('clock e tempo', () => {
    expect(clock(5200)).toBe('5,20 GHz')
    expect(clock(800)).toBe('800 MHz')
    expect(duration(90_061_000)).toBe('1 d 1 h')
    expect(timer(125)).toBe('02:05')
    expect(ago(1000, 1000 + 86_400_000)).toBe('ontem')
    expect(isoDate('2025-08-20')).toBe('20/08/2025')
    expect(isoDate('antiga')).toBe('antiga')
    expect(driverDate(Date.UTC(2026, 11, 1))).toBe('01/12/2026')
    const at = (d: number, h: number) => new Date(2026, 11, d, h).getTime()
    expect(ago(at(21, 20), at(23, 8))).toBe('há 2 dias')
    expect(ago(at(19, 13), at(23, 8))).toBe('há 4 dias')
  })
  it('busca sem acento', () => {
    expect(fold('Visão Geral')).toBe('visao geral')
  })
})
