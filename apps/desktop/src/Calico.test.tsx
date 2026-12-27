import { act, render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, expect, it, vi } from 'vitest'
import { Calico } from './Calico'

const cat = () => screen.getByRole('button', { name: '三花猫动画' })

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  localStorage.clear()
})

it('remembers a keyboard or pointer choice when the library reopens', async () => {
  const user = userEvent.setup()
  const first = render(<Calico />)
  expect(cat()).toHaveAttribute('aria-pressed', 'true')
  await user.tab()
  expect(cat()).toHaveFocus()
  await user.keyboard('{Enter}')
  expect(cat()).toHaveAttribute('aria-pressed', 'false')
  first.unmount()
  render(<Calico />)
  expect(cat()).toHaveAttribute('aria-pressed', 'false')
  await user.click(cat())
  expect(cat()).toHaveAttribute('aria-pressed', 'true')
})

it('describes task transitions without re-enabling animations or stealing focus', async () => {
  const user = userEvent.setup()
  const view = render(<Calico />)
  await user.click(cat())
  for (const [state, text] of [
    ['translating', '翻译中'], ['paused', '已暂停'], ['done', '已完成'], ['error', '遇到问题'], ['idle', '休息'],
  ] as const) {
    view.rerender(<Calico state={state} />)
    expect(cat()).toHaveAccessibleDescription(expect.stringContaining(text))
    expect(cat()).toHaveAttribute('aria-pressed', 'false')
    expect(cat()).toHaveFocus()
  }
})

it('respects live reduced motion and restores the previous choice when it ends', async () => {
  const user = userEvent.setup()
  const query = Object.assign(new EventTarget(), { matches: true })
  vi.stubGlobal('matchMedia', (value: string) => value === '(prefers-reduced-motion: reduce)' ? query : undefined)
  render(<Calico state="translating" />)
  expect(cat()).toHaveAccessibleDescription(/减少动态效果/)
  expect(cat()).toHaveAttribute('aria-pressed', 'false')
  await user.click(cat())
  expect(cat()).toHaveAttribute('aria-pressed', 'false')
  act(() => { query.matches = false; query.dispatchEvent(new Event('change')) })
  expect(cat()).toHaveAttribute('aria-pressed', 'true')
  await user.click(cat())
  for (const matches of [true, false]) {
    act(() => { query.matches = matches; query.dispatchEvent(new Event('change')) })
    expect(cat()).toHaveAttribute('aria-pressed', 'false')
  }
})

it('still works with a blocked WebView storage profile', async () => {
  const user = userEvent.setup()
  const blocked = () => { throw new DOMException('blocked', 'SecurityError') }
  vi.spyOn(Storage.prototype, 'getItem').mockImplementation(blocked)
  vi.spyOn(Storage.prototype, 'setItem').mockImplementation(blocked)
  render(<Calico />)
  await user.click(cat())
  expect(cat()).toHaveAttribute('aria-pressed', 'false')
})
