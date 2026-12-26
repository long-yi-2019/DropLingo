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

const numeric = {
  file: 'stats.rpy', line: 5, source: '[coins]', kind: 'skip' as const, valueType: '整数',
  origin: '数值运算', reason: '只显示金币数量', candidates: [],
}
const inferred: TranslationState = {
  ...state, sites: 12, unknown: 3, unverified: 1, covered: 9, missing: 0, ineffective: 0, repairable: 0,
  skipped: 1, risks: 1, findings: [
    numeric,
    { file: 'combat.rpy', line: 27, source: '[result]', kind: 'risk', valueType: '整数或文本',
      origin: '战斗分支', reason: '未命中时会显示原文', candidates: ['MISS', '<b>Blocked</b>'] },
    { file: 'guild.rpy', line: 32, source: '[badge]', kind: 'review', valueType: '枚举',
      origin: '任务奖励', reason: '需要核对代号', candidates: ['A', 'B'] },
  ],
}

it('separates inferred outcomes from raw paths and shows one evidence group at a time', async () => {
  const user = userEvent.setup()
  render(report({ ...inferred, checked: false, covered: 0 }))
  expect(section()).toHaveTextContent(/查找译文 6.*直接显示 2.*混合路径 1.*未知 3/)
  for (const label of ['可能漏译 1', '无需翻译 1', '待核实 1']) expect(section()).toHaveTextContent(label)
  expect(section()).not.toHaveTextContent(/缺少译文|MISS|coins|badge/)
  const risk = button(/查看可能漏译/)
  await user.click(risk)
  expect(risk).toHaveAttribute('aria-expanded', 'true')
  const details = within(section()).getByRole('list', { name: '可能漏译依据' })
  for (const detail of ['combat.rpy', '第 27 行', '[result]', '整数或文本', '战斗分支', '未命中时会显示原文', 'MISS', '<b>Blocked</b>']) {
    expect(details).toHaveTextContent(detail)
  }
  await user.click(button(/查看无需翻译/))
  expect(risk).toHaveAttribute('aria-expanded', 'false')
  expect(section()).not.toHaveTextContent('MISS')
  expect(section()).toHaveTextContent('只显示金币数量')
  await user.click(button(/查看待核实/))
  expect(section()).toHaveTextContent('需要核对代号')
  await user.click(button(/查看分析详情/))
  expect(section()).toHaveTextContent(example.source)
  expect(section()).not.toHaveTextContent('[badge]')
})

it('distinguishes a static risk from a confirmed missing key or a repair request', () => {
  const integrity = { ...checks, translationState: inferred }
  expect(status(integrity)).toBe('有提示')
  expect(status({ ...checks, translationState: { ...inferred, risks: 0, skipped: 2 } })).toBe('抽查通过')
  render(<IntegritySheet api={bridge} game={{ ...installed, integrity }} mode={null}
    settings={null} dismiss={vi.fn()} update={vi.fn()} />)
  for (const label of ['已匹配译文 9', '可能漏译 1', '缺少译文 0', '待核实 1', '可能未生效 0', '无需翻译 1']) {
    expect(section()).toHaveTextContent(label)
  }
  expect(section()).not.toHaveTextContent('查找译文 6')
  expect(screen.queryByRole('button', { name: /自动.*复测/ })).toBeNull()
  expect(screen.getByText('回放中的疑似漏译')).toBeInTheDocument()
})

it('pages through evidence samples while retaining the backend counts', async () => {
  const user = userEvent.setup()
  const findings = Array.from({ length: 21 }, (_, i) => ({ ...numeric, source: '[count' + i + ']' }))
  render(report({ ...inferred, sites: 39, unknown: 30, skipped: 30, risks: 0, unverified: 0, findings }))
  expect(section()).toHaveTextContent('无需翻译 30')
  expect(screen.queryByRole('button', { name: /查看可能漏译/ })).toBeNull()
  expect(button(/查看无需翻译/)).toHaveTextContent('示例 21 条')
  await user.click(button(/查看无需翻译/))
  expect(section()).toHaveTextContent('[count0]')
  expect(section()).not.toHaveTextContent('[count20]')
  await user.click(button('下一页'))
  expect(section()).toHaveTextContent('[count20]')
  expect(section()).not.toHaveTextContent('[count0]')
  await user.click(button('上一页'))
  expect(section()).toHaveTextContent('[count0]')
})

it('clarifies how the previously unknown paths were classified without inventing counts for older reports', () => {
  const { rerender } = render(report({ ...inferred, checked: false }))
  expect(section()).toHaveTextContent('未知位置中')
  rerender(report({ ...state, checked: false }))
  expect(section()).not.toHaveTextContent(/未知位置中|待核实|可能漏译|无需翻译/)
})

it('shows only the proposed lookup edits during local repair confirmation', async () => {
  const user = userEvent.setup()
  const integrity = { ...checks, translationState: { ...inferred, covered: 8, ineffective: 1, repairable: 1 } }
  render(<IntegritySheet api={bridge} game={{ ...installed, integrity }} mode={null}
    settings={null} dismiss={vi.fn()} update={vi.fn()} />)
  await user.click(button(/查看可能漏译/))
  expect(section()).toHaveTextContent('MISS')
  await user.click(button('自动修复并复测'))
  expect(section()).not.toHaveTextContent('MISS')
  expect(section()).toHaveTextContent(example.after)
  expect(button('确认修复 1 处')).toBeEnabled()
})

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

it('explains when a known direct-display code joins the unknown set', () => {
  render(report({ ...inferred, checked: false, unverified: 2 }))
  expect(section()).toHaveTextContent(/未知 3 处.*直接显示的代号 1 处/)
})
