import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { expect, it, vi } from 'vitest'
import { bridge, type Compatibility, type Integrity } from './bridge'
import { CompatibilitySheet } from './GameTools'
import { IntegritySheet } from './Integrity'

const info: Compatibility = {
  level: 'warning', title: '夜行列车', version: '1.0', engine: '8.6.2', canLaunch: true,
  checks: [], occurrences: 96, unique: 49, excluded: ['Already translated'], estimates: {},
}
const sample = {
  file: 'events/route.rpyc', line: 37, source: 'Your ticket is ready.',
  path: ['announce', 'queue["body"]', 'text notice'], kind: '调用',
}
const flow = {
  sites: 8, resolved: 5, partial: 1, unknown: 2, added: 7, truncated: false,
  examples: [sample, { ...sample, source: 'Price: {price}', kind: '待确认模板' }],
}
const report = (data: Compatibility) => <CompatibilitySheet info={data} count={48} remaining={false} dismiss={vi.fn()} />

it('counts dynamic sites separately from distinct strings and hides source text until requested', async () => {
  render(report({ ...info, flow }))
  const user = userEvent.setup()
  const section = screen.getByRole('region', { name: '动态文本分析' })
  expect(section).toHaveTextContent(/常规提取 41 条.*追踪新增 7 条/)
  expect(section).toHaveTextContent(/8 处动态显示位置.*62.5%/)
  expect(section).toHaveTextContent(/已解析 5.*部分解析 1.*未解析 2/)
  const examples = within(section).getByRole('button', { name: /查看来源示例/ })
  expect(examples).toHaveAttribute('aria-expanded', 'false')
  expect(section).not.toHaveTextContent(sample.source)
  await user.click(examples)
  expect(examples).toHaveAttribute('aria-expanded', 'true')
  expect(within(section).getByText(sample.source)).toBeVisible()
  expect(section).toHaveTextContent(/调用.*events\/route.rpyc.*37/)
  expect(section).toHaveTextContent('announce → queue["body"] → text notice')
  expect(section).toHaveTextContent(/待确认模板.*不会自动加入/)
  await user.click(examples)
  expect(section).not.toHaveTextContent(sample.source)
})

it('does not present incomplete analysis as complete or require examples', () => {
  const { rerender } = render(report({
    ...info, flow: { ...flow, truncated: true, examples: [], sites: 10_000, resolved: 9_999, unknown: 0 },
  }))
  const section = screen.getByRole('region', { name: '动态文本分析' })
  expect(section).toHaveTextContent(/达到分析上限/)
  expect(section).not.toHaveTextContent('100%')
  expect(within(section).queryByRole('button')).toBeNull()
  rerender(report({ ...info, flow: { ...flow, sites: 0, resolved: 0, partial: 0, unknown: 0, truncated: true } }))
  expect(section).toHaveTextContent('追踪新增 7 条')
  expect(section).not.toHaveTextContent(/NaN|Infinity|100%/)
})

it('omits dynamic analysis when absent or empty', () => {
  const { rerender } = render(report(info))
  expect(screen.queryByText('动态文本分析')).toBeNull()
  rerender(report({ ...info, flow: {
    sites: 0, resolved: 0, partial: 0, unknown: 0, added: 0, truncated: false, examples: [],
  } }))
  expect(screen.queryByText('动态文本分析')).toBeNull()
})

it('reports pending sites after installation without counting them as missing translations', () => {
  const integrity: Integrity = {
    total: 48, missingKeys: 0, supplemental: 2, uncertain: 3, fallbacks: 0, uncheckedFonts: 0,
    playback: null, unmatched: 0, repairable: 0, ticket: '', note: '',
  }
  const game = {
    name: '夜行列车', path: 'D:/demo', count: 48, installed: true, warnings: [],
    compatibility: { ...info, flow }, integrity,
  }
  render(<IntegritySheet api={bridge} game={game} mode={null} settings={null} dismiss={vi.fn()} update={vi.fn()} />)
  const dialog = screen.getByRole('dialog')
  expect(dialog).toHaveTextContent(/追踪新增 7 条.*部分解析 1 处.*未解析 2 处/)
  expect(dialog).not.toHaveTextContent(/3 处动态表达式无法静态确认|缺少 3 条/)
  expect(dialog).toHaveTextContent('未走到的分支')
  expect(dialog).not.toHaveTextContent(sample.source)
})
