import { act, render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, expect, it, vi } from 'vitest'
import { ThemePicker } from './theme'

const root = document.documentElement
const trigger = () => screen.getByRole('button', { name: '切换主题' })
const item = (name: string) => screen.getByRole('menuitemradio', { name })

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  localStorage.clear()
  delete root.dataset.theme
})

it('defaults to night and remembers a manual choice without touching unrelated data', async () => {
  const user = userEvent.setup()
  localStorage.setItem('other', 'still here')
  const view = render(<ThemePicker />)
  expect(root.dataset.theme).toBe('night')
  await user.click(trigger())
  expect(item('黑夜模式')).toHaveAttribute('aria-checked', 'true')
  await user.click(item('白天模式'))
  expect(trigger()).toHaveFocus()
  expect(root.dataset.theme).toBe('day')
  expect(screen.queryByRole('menu')).not.toBeInTheDocument()
  expect(localStorage.getItem('droplingo.theme')).toBe('day')
  expect(localStorage.getItem('other')).toBe('still here')
  view.unmount()
  render(<ThemePicker />)
  expect(root.dataset.theme).toBe('day')
  await user.click(trigger())
  await user.click(item('黑夜模式'))
  expect(root.dataset.theme).toBe('night')
})

it('follows live system changes only while the selected preference is system', async () => {
  const user = userEvent.setup()
  const query = Object.assign(new EventTarget(), { matches: false })
  const match = vi.fn(() => query)
  vi.stubGlobal('matchMedia', match)
  const view = render(<ThemePicker />)
  await user.click(trigger())
  await user.click(item('跟随系统'))
  expect(match).toHaveBeenCalledWith('(prefers-color-scheme: dark)')
  expect(root.dataset.theme).toBe('day')
  act(() => {
    query.matches = true
    query.dispatchEvent(new Event('change'))
  })
  expect(root.dataset.theme).toBe('night')
  expect(localStorage.getItem('droplingo.theme')).toBe('system')
  view.unmount()
  render(<ThemePicker />)
  await user.click(trigger())
  expect(item('跟随系统')).toHaveAttribute('aria-checked', 'true')
  await user.click(item('黑夜模式'))
  act(() => {
    query.matches = false
    query.dispatchEvent(new Event('change'))
  })
  expect(root.dataset.theme).toBe('night')
})

it('supports keyboard navigation, Escape, Tab and clicking outside', async () => {
  const user = userEvent.setup()
  render(<><ThemePicker /><button>其他操作</button></>)
  await user.tab()
  expect(trigger()).toHaveFocus()
  await user.keyboard('{Enter}')
  expect(item('黑夜模式')).toHaveFocus()
  await user.keyboard('{ArrowDown}')
  expect(item('白天模式')).toHaveFocus()
  await user.keyboard('{Escape}')
  expect(trigger()).toHaveFocus()
  expect(trigger()).toHaveAttribute('aria-expanded', 'false')
  expect(root.dataset.theme).toBe('night')
  await user.keyboard('{ArrowDown}{Home}{ArrowDown}{Enter}')
  expect(root.dataset.theme).toBe('day')
  await user.click(trigger())
  await user.tab()
  expect(screen.queryByRole('menu')).not.toBeInTheDocument()
  expect(screen.getByRole('button', { name: '其他操作' })).toHaveFocus()
  await user.click(trigger())
  await user.tab({ shift: true })
  expect(trigger()).toHaveFocus()
  expect(screen.queryByRole('menu')).not.toBeInTheDocument()
  await user.click(trigger())
  await user.click(document.body)
  expect(trigger()).toHaveAttribute('aria-expanded', 'false')
})

it('ignores unrecognized values and still switches if persistent storage is blocked', async () => {
  const user = userEvent.setup()
  localStorage.setItem('droplingo.theme', 'broken')
  const view = render(<ThemePicker />)
  expect(root.dataset.theme).toBe('night')
  view.unmount()
  vi.spyOn(window, 'localStorage', 'get').mockImplementation(() => { throw new Error('unavailable') })
  render(<ThemePicker />)
  await user.click(trigger())
  await user.click(item('白天模式'))
  expect(root.dataset.theme).toBe('day')
})
