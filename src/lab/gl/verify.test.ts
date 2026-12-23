import { describe, expect, it } from 'vitest'
import { mismatches, reference } from './verify'

describe('conferência da GPU', () => {
  it('a referência é determinística e depende do sal', () => {
    const a = reference(0, 8)
    expect(reference(0, 8)).toEqual(a)
    expect(reference(1, 8)).not.toEqual(a)
    for (let i = 2; i < a.length; i += 4) expect(a[i]).toBeLessThan(4093)
  })

  it('os valores de ponto flutuante cabem na faixa exata de 24 bits', () => {
    expect(4092 * 1021 + 17).toBeLessThan(2 ** 24)
    expect(4090 * 787 + 4092).toBeLessThan(2 ** 24)
  })

  it('conta pontos diferentes', () => {
    const ref = reference(2, 4)
    const img = new Uint32Array(128 * 128 * 4)
    for (let y = 0; y < 128; y++) for (let x = 0; x < 128; x++) for (let k = 0; k < 4; k++) img[(y * 128 + x) * 4 + k] = ref[((y % 64) * 64 + (x % 64)) * 4 + k]!
    expect(mismatches(img, ref, 128)).toBe(0)
    img[4 * 777 + 1]! ^= 1
    img[4 * 9000]! ^= 4
    expect(mismatches(img, ref, 128)).toBe(2)
  })
})
