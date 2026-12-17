import { afterEach, expect, it, vi } from 'vitest'
import type { DirectiveBinding } from 'vue'
import { circleOf, circleSegments, SIZE_CIRCLE_MS, sizeCircle, vSizeCircle } from './size-circle'

const binding = (value: number) => ({ value }) as DirectiveBinding<number>

afterEach(() => vi.useRealTimers())

it('puts the circle at the box centre with the diameter in part units', () => {
  const { center, radius } = circleOf(
    [
      [0, -2, 4],
      [10, 2, 8],
    ],
    25.4,
    'inch',
  )
  expect(center).toEqual([5, 0, 6])
  expect(radius).toBeCloseTo(0.5)
  const ends = circleSegments(center, radius, [1, 0, 0], [0, 1, 0], 4)
  expect(Array.from(ends.slice(0, 6))).toEqual([5.5, 0, 6, 5, 0.5, 6])
  expect(Array.from(ends.slice(-3))).toEqual([5.5, 0, 6])
})

it('shows the circle on focus and input, and hides it on blur or 2 s after the last change', () => {
  vi.useFakeTimers()
  const el = document.createElement('input')
  el.type = 'range'
  vSizeCircle.mounted!(el, binding(5), null!, null!)
  el.dispatchEvent(new Event('focus'))
  expect(sizeCircle.value).toBe(5)
  vi.advanceTimersByTime(SIZE_CIRCLE_MS - 1)
  vSizeCircle.updated!(el, binding(7), null!, null!)
  el.dispatchEvent(new Event('input'))
  vi.advanceTimersByTime(SIZE_CIRCLE_MS - 1)
  expect(sizeCircle.value).toBe(7)
  vi.advanceTimersByTime(1)
  expect(sizeCircle.value).toBeNull()
  vSizeCircle.updated!(el, binding(8), null!, null!)
  expect(sizeCircle.value).toBeNull()

  el.dispatchEvent(new Event('pointerdown'))
  vi.advanceTimersByTime(10 * SIZE_CIRCLE_MS)
  expect(sizeCircle.value).toBe(8)
  dispatchEvent(new Event('pointerup'))
  vi.advanceTimersByTime(SIZE_CIRCLE_MS)
  expect(sizeCircle.value).toBeNull()

  const field = document.createElement('input')
  field.type = 'number'
  vSizeCircle.mounted!(field, binding(3), null!, null!)
  field.dispatchEvent(new Event('focus'))
  field.value = '4.5'
  field.dispatchEvent(new Event('input'))
  expect(sizeCircle.value).toBe(4.5)
  field.dispatchEvent(new Event('blur'))
  expect(sizeCircle.value).toBeNull()
})
