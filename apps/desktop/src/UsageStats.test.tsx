import { render, screen } from '@testing-library/react'
import { expect, it } from 'vitest'
import { UsageDetails } from './UsageStats'

const stage = {
  requests: 1, input: 2000, output: 120, cached: 1600, reportedInput: 2000, unknown: 0,
  retries: 0, throttled: 0, elapsedMs: 100, cost: .023, saved: .001, pending: 0, unpriced: 0,
}
const total = { ...stage, reservedCost: 0, reservedTokens: 0, blocked: false }

it('weights only translation and review using reported inputs, separate from analysis and polish', () => {
  const stages = {
    analyze: { ...stage, cached: 0 }, translate: stage,
    review: { ...stage, input: 8000, reportedInput: 8000, cached: 1000 },
    polish: { ...stage, cached: 2000 },
  }
  render(<UsageDetails usage={{ ...total, requests: 4, input: 14000, output: 480, cached: 4600, reportedInput: 14000, stages }} />)
  expect(screen.getByText(/正文 \+ 校对累计命中率/)).toHaveTextContent('26%')
  expect(screen.getByLabelText('正文累计用量')).toHaveTextContent(/输入 2,000.*输出 120.*命中 1,600.*未命中 400.*80%.*¥0.023/)
  expect(screen.getByLabelText('校对累计用量')).toHaveTextContent(/命中 1,000.*未命中 7,000.*12.5%/)
  expect(screen.getByLabelText('分析累计用量')).toHaveTextContent(/命中 0.*未命中 2,000.*0%/)
  expect(screen.getByLabelText('精校累计用量')).toHaveTextContent(/命中 2,000.*未命中 0.*100%/)
  expect(screen.queryByText(/本轮|本次/)).not.toBeInTheDocument()
})

it('only classifies reported cache tokens and labels missing prices, gaps and legacy requests', () => {
  const stages = {
    translate: { ...stage, requests: 2, reportedInput: 1000, cached: 500, unpriced: 1 },
    review: { ...stage, reportedInput: 0, cached: 0, cost: 0, unpriced: 1 },
    polish: { ...stage, input: 0, output: 0, reportedInput: 0, cached: 0, unknown: 1, cost: 0 },
  }
  render(<UsageDetails usage={{ ...total, requests: 9, input: 4500, output: 250, cached: 500, reportedInput: 1000, stages }} />)
  expect(screen.getByText(/正文 \+ 校对累计命中率/)).toHaveTextContent('50%（部分）')
  expect(screen.getByLabelText('正文累计用量')).toHaveTextContent(/未命中 500.*50%（部分）.*部分预估费用/)
  expect(screen.getByLabelText('校对累计用量')).toHaveTextContent(/命中率未知.*未计价/)
  expect(screen.getByLabelText('校对累计用量')).not.toHaveTextContent(/未命中 2,000|0%|¥/)
  expect(screen.getByLabelText('精校累计用量')).toHaveTextContent('用量未知')
  expect(screen.getByText(/5 次.*未分阶段/)).toBeVisible()
})

it('retains historical totals without fabricating phase-specific data', () => {
  render(<UsageDetails usage={{ ...total, requests: 9 }} />)
  expect(screen.getByText(/9 次.*未分阶段/)).toBeVisible()
  expect(screen.getByText(/缓存命中 1,600/)).toBeVisible()
  expect(screen.queryByText(/正文 \+ 校对/)).not.toBeInTheDocument()
})
