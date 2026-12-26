import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { expect, it, vi } from 'vitest'
import { bridge, type Compatibility, type Integrity, type TranslationState } from './bridge'
import { CompatibilitySheet } from './GameTools'
import { IntegritySheet, status } from './Integrity'

const info: Compatibility = {
  level: 'warning', title: '夜行列车', version: '1.0', engine: '8.6.2', canLaunch: true,
  checks: [], occurrences: 6, unique: 4, excluded: [], estimates: {},
}
const example = {
  file: 'ui/bag.rpy', line: 37, source: '[label]: [hint]', state: 'raw' as const,
  reason: '物品名称与说明没有查找译文。', before: '[label]：[hint]', after: '[label!t]：[hint!t]',
}
const state: TranslationState = {
  sites: 10, lookup: 6, raw: 2, mixed: 1, unknown: 1, checked: true, covered: 5,
  ineffective: 2, missing: 1, unverified: 2, repairable: 1, repaired: 0, examples: [example],
}
const checks: Integrity = {
  total: 4, missingKeys: 0, supplemental: 0, uncertain: 0, fallbacks: 0, uncheckedFonts: 0,
  playback: { menu: true, input: true, dialogue: true, opening: true, complete: true,
    layouts: 4, missing: 0, italic: 0, missingChars: '' },
  unmatched: 0, repairable: 0, ticket: '', note: '', translationState: state,
}
const installed = {
  name: '夜行列车', path: 'D:/demo', count: 4, installed: true, warnings: [],
  compatibility: { ...info, translationState: state }, integrity: checks,
}
const report = (translationState?: TranslationState) =>
  <CompatibilitySheet info={{ ...info, translationState }} count={4} remaining={false} dismiss={vi.fn()} />
const section = () => screen.getByRole('region', { name: '翻译状态分析' })
const button = (name: string | RegExp) => screen.getByRole('button', { name })

it('shows pre-install evidence without treating unverified positions as missing translations', () => {
  const { rerender } = render(report({ ...state, checked: false }))
  expect(section()).toHaveTextContent(/10 处.*查找译文 6.*直接显示 2.*混合路径 1.*未知 1/)
  expect(section()).toHaveTextContent(/安装补丁后/)
  expect(section()).not.toHaveTextContent(/缺少译文|可自动修复|可能未生效/)
  rerender(report())
  expect(screen.queryByRole('region', { name: '翻译状态分析' })).toBeNull()
  rerender(report({ ...state, sites: 0, examples: [], repairable: 0 }))
  expect(screen.queryByRole('region', { name: '翻译状态分析' })).toBeNull()
})

it('shows checked counts and optional examples while keeping compatibility read-only', async () => {
  const user = userEvent.setup()
  render(report(state))
  expect(section()).toHaveTextContent(/已匹配译文 5.*可能未生效 2.*缺少译文 1.*待核实 2/)
  expect(section()).toHaveTextContent(/可自动修复 1 处.*完整性检查/)
  const toggle = button(/查看分析详情/)
  expect(toggle).toHaveAttribute('aria-expanded', 'false')
  expect(section()).not.toHaveTextContent(example.source)
  await user.click(toggle)
  const list = within(section()).getByRole('list', { name: '翻译状态示例' })
  expect(list).toHaveTextContent(/直接显示.*ui\/bag.rpy.*37/)
  for (const text of [example.source, example.reason, example.before, example.after]) expect(list).toHaveTextContent(text)
  expect(screen.queryByRole('button', { name: '自动修复并复测' })).toBeNull()
  await user.click(toggle)
  expect(section()).not.toHaveTextContent(example.source)
})

it('asks before a local repair, accepts a game with no model and reuses the replay returned by the backend', async () => {
  const user = userEvent.setup()
  const done: Integrity = { ...checks, translationState: { ...state,
    covered: 8, ineffective: 0, missing: 0, repaired: 1, repairable: 0, examples: [] } }
  const repairLookups = vi.fn().mockResolvedValue(done)
  const repairVisible = vi.fn()
  const inspectIntegrity = vi.fn()
  const update = vi.fn()
  render(<IntegritySheet api={{ ...bridge, repairLookups, repairVisible, inspectIntegrity }}
    game={installed} mode={null} settings={null} dismiss={vi.fn()} update={update} />)
  expect(status(checks)).toBe('待处理')
  await user.click(button('自动修复并复测'))
  expect(section()).toHaveTextContent(example.after)
  expect(section()).toHaveTextContent(/备份.*不调用模型/)
  await user.click(button('取消'))
  expect(repairLookups).not.toHaveBeenCalled()
  await user.click(button('自动修复并复测'))
  await user.click(button('确认修复 1 处'))
  expect(repairLookups.mock.calls).toEqual([[null]])
  expect(inspectIntegrity).not.toHaveBeenCalled()
  expect(repairVisible).not.toHaveBeenCalled()
  expect(update.mock.calls[0][0]).toEqual(done)
  expect(section()).toHaveTextContent('已修复 1 处')
  expect(screen.queryByRole('button', { name: '自动修复并复测' })).toBeNull()
})

it('discards stale local and paid actions after a failed repair and requires a fresh inspection', async () => {
  const user = userEvent.setup()
  const repairLookups = vi.fn().mockRejectedValue(new Error('检查结果已过期，请重新检查当前补丁。'))
  const repairVisible = vi.fn()
  const inspectIntegrity = vi.fn().mockResolvedValue({ ...checks, translationState: { ...state, repairable: 0 } })
  const update = vi.fn()
  const game = { ...installed, integrity: { ...checks, repairable: 2, ticket: 'visible' } }
  const settings = { configured: true, model: 'mock', baseUrl: '', rememberKey: false, hasKey: true }
  render(<IntegritySheet api={{ ...bridge, repairLookups, repairVisible, inspectIntegrity }}
    game={game} mode="expert" settings={settings} dismiss={vi.fn()} update={update} />)
  expect(button('自动补译并复测')).toBeEnabled()
  await user.click(button('自动补译并复测'))
  expect(button('自动修复并复测')).toBeDisabled()
  expect(button('确认补译 2 条')).toBeEnabled()
  await user.click(button('取消'))
  expect(repairLookups).not.toHaveBeenCalled()
  expect(repairVisible).not.toHaveBeenCalled()
  await user.click(button('自动修复并复测'))
  expect(screen.queryByRole('button', { name: '自动补译并复测' })).toBeNull()
  await user.click(button('确认修复 1 处'))
  expect(await screen.findByRole('alert')).toHaveTextContent(/已过期/)
  expect(repairLookups.mock.calls).toEqual([['expert']])
  expect(repairVisible).not.toHaveBeenCalled()
  expect(update.mock.calls[0][0]).toBeUndefined()
  expect(screen.queryByRole('button', { name: /自动.*复测/ })).toBeNull()
  await user.click(button('开始检查'))
  expect(inspectIntegrity).toHaveBeenCalledWith('expert')
  expect(section()).toHaveTextContent('可能未生效 2')
  expect(screen.queryByRole('button', { name: /自动.*复测/ })).toBeNull()
})
