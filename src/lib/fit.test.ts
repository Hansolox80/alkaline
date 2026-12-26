import { expect, it } from 'vitest'
import { fitting } from './fit'

const GAP = 2
const MORE = 60
const tabs = [70, 80, 90, 100, 110]

it('shows every tab when there is room, without keeping any for the menu', () => {
  expect(fitting(tabs, 0, 458, GAP, MORE)).toEqual([0, 1, 2, 3, 4])
})

it('one pixel less already asks for the menu, which also needs its room', () => {
  // 70 + 80 + 90 + 100 and the menu are 408 with the gaps.
  expect(fitting(tabs, 0, 457, GAP, MORE)).toEqual([0, 1, 2, 3])
  expect(fitting(tabs, 0, 408, GAP, MORE)).toEqual([0, 1, 2, 3])
  expect(fitting(tabs, 0, 407, GAP, MORE)).toEqual([0, 1, 2])
})

it('the tab that is open always shows, in the place of the last ones', () => {
  // Without it, 0, 1 and 2 would fit. With its 110, only the first two do.
  expect(fitting(tabs, 4, 330, GAP, MORE)).toEqual([0, 1, 4])
  expect(fitting(tabs, 2, 330, GAP, MORE)).toEqual([0, 1, 2])
})

it('keeps the open tab even in a window that is too narrow for it', () => {
  expect(fitting(tabs, 3, 40, GAP, MORE)).toEqual([3])
})

it('has nothing to show without tabs', () => {
  expect(fitting([], -1, 300, GAP, MORE)).toEqual([])
})
