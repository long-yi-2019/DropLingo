import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { expect, it, vi } from 'vitest'
import { bridge, type Bridge, type Forecast, type Game, type Task, type Usage } from './bridge'
import App from './App'
import { initialOptions } from './Modes'

const base = { requests: 19, tokens: 2300000, input: 2000000, output: 300000, seconds: 7200, problem: '' }
const forecast: Forecast = {
  ...base, cached: 1000000, samples: 150, current: 0, timeError: .25, tokenError: .1, remaining: 48,
}
const sample: Forecast = { ...forecast, samples: 155, current: 5, remaining: 41 }
const game: Game = {
  name: 'NightTrain', path: 'D:\\夜行列车', count: 48, installed: false, warnings: [],
  compatibility: {
    level: 'warning', engine: '8.6.2', version: '1.2', title: '夜行列车', canLaunch: true,
    occurrences: 65, unique: 50, excluded: ['Outside', 'Inside'],
    estimates: { fast: base, quality: base, expert: base },
    checks: [{ level: 'warning', label: '默认语言表', detail: '已排除 2 个冲突键' }],
  },
}
const policy = { inputPrice: 2, outputPrice: 8, cachedPrice: .04, costLimit: 8, tokenLimit: 4000000 }
const config = { configured: true, hasKey: true, rememberKey: false, baseUrl: 'https://example.test/v1', model: 'test', policy }
const usage: Usage = {
  input: 10000, reportedInput: 10000, output: 1200, cached: 8200, cost: 1, requests: 5, retries: 0, unknown: 0,
  saved: 0, reservedCost: 0, reservedTokens: 0, pending: 0, elapsedMs: 1200, blocked: false, throttled: 0,
}
const fast = initialOptions('fast')
const trial: Task = {
  options: fast, promptMatches: true, promptVersion: '0.8.1', done: 7, total: 48, compatible: true, sourceMatches: true,
  flagged: 0, installed: false, calibration: true, usage, forecast: sample, stage: 'translating',
}
const expert = { ...trial, done: 0, options: initialOptions('expert'), calibration: false }

const button = (name: string) => screen.getByRole('button', { name })
async function mount(changes: Partial<Bridge> = {}) {
  const user = userEvent.setup()
  let onDrop!: (path: string) => void
  const api: Bridge = {
    ...bridge, onDrop: async listen => { onDrop = listen; return () => {} },
    getSettings: async () => config, scan: async () => game,
    memorySources: async () => [], tasks: async () => [],
    prepareExpert: async () => expert, rows: async () => ({ total: 0, rows: [] }), scenes: async () => [],
    analyze: vi.fn(async () => ({ world: '神话', terms: [] })),
    forecast: vi.fn(async () => forecast),
    translate: vi.fn(async () => trial),
    ...changes,
  }
  render(<App api={api} />)
  await act(async () => onDrop(game.path))
  return { user, api }
}

it('uses the selected model cache rate, ranges and current stage without sending game text', async () => {
  const { api, user } = await mount()
  await waitFor(() => expect(screen.getByRole('region', { name: '整作估算' }))
    .toHaveTextContent(/历史.*19 次请求.*1 小时 30 分.*2 小时 30 分.*¥4.00.*¥4.88/))
  await user.click(button('估算详情'))
  const detail = screen.getByRole('dialog', { name: '翻译估算' })
  expect(detail).toHaveTextContent(/缓存命中率.*50%/)
  expect(detail).toHaveTextContent(/150 次/)
  expect(detail).toHaveTextContent('¥4.44')
  await user.click(button('关闭'))
  await user.click(button('质量'))
  await waitFor(() => expect(api.forecast).toHaveBeenLastCalledWith(expect.objectContaining({ mode: 'quality' }), false, true))
  expect(screen.queryByRole('button', { name: '试译并估算' })).toBeNull()
  expect(api.analyze).not.toHaveBeenCalled()
  expect(api.translate).not.toHaveBeenCalled()
  await user.click(button('AI 分析游戏'))
  await user.click(button('继续'))
  await waitFor(() => expect(api.forecast).toHaveBeenLastCalledWith(expect.objectContaining({ world: '神话' }), false, false))
  await user.click(button('试译并估算'))
  expect(screen.getByRole('dialog')).toHaveTextContent(/分析.*单独计费/)
  await user.click(button('开始试译'))
  expect(api.translate).toHaveBeenCalledWith(expect.any(Function), expect.objectContaining({ mode: 'quality', world: '神话' }), false,
    { batches: 6, tokens: 60000, requests: 20 })
})

it('asks for an independent trial limit, sends nothing on cancel, then resumes only on request', async () => {
  const translate = vi.fn().mockResolvedValueOnce(trial).mockResolvedValue({ ...trial, calibration: false, done: 48, installed: true })
  const { user } = await mount({ translate })
  await user.click(button('试译并估算'))
  expect(screen.getByRole('dialog')).toHaveTextContent('已排除 2 个冲突键')
  await user.click(button('取消'))
  expect(translate).not.toHaveBeenCalled()
  await user.click(button('试译并估算'))
  const change = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } })
  for (const [label, bad, valid] of [['试译批次', '33', '4'], ['Token 上限', '9999', '42000'], ['请求上限', '2.1', '12']]) {
    change(label, bad)
    expect(button('开始试译')).toBeDisabled()
    change(label, valid)
  }
  await user.click(button('开始试译'))
  expect(translate).toHaveBeenCalledWith(expect.any(Function), expect.objectContaining({ mode: 'fast' }), false,
    { batches: 4, tokens: 42000, requests: 12 })
  const result = await screen.findByRole('dialog', { name: '试译结果' })
  expect(result).toHaveTextContent(/7.*已保存/)
  expect(result).toHaveTextContent(/剩余.*41 条/)
  expect(translate).toHaveBeenCalledOnce()
  await user.click(within(result).getByRole('button', { name: '继续汉化' }))
  expect(translate).toHaveBeenLastCalledWith(expect.any(Function), fast, true)
  expect(translate).toHaveBeenCalledTimes(2)
})

it('does not start trial over an existing installation or a saved task and ignores stale mode estimates', async () => {
  let finish!: (value: Forecast) => void
  const first = new Promise<Forecast>(resolve => { finish = resolve })
  const { user, api } = await mount({
    scan: async () => ({ ...game, installed: true, tasks: [{ ...trial, calibration: false }] }),
    forecast: vi.fn(async opts => opts.mode === 'fast' ? first : { ...forecast, requests: 81 }),
  })
  expect(screen.queryByRole('button', { name: '试译并估算' })).toBeNull()
  await waitFor(() => expect(api.forecast).toHaveBeenCalledWith(fast, true, false))
  await user.click(button('质量'))
  const line = () => screen.getByRole('region', { name: '整作估算' })
  await waitFor(() => expect(line()).toHaveTextContent('81 次请求'))
  await act(async () => finish(forecast))
  expect(line()).toHaveTextContent('81 次请求')
})

it('keeps unknown cache and missing prices distinct from zero and surfaces cold-start uncertainty', async () => {
  const { user } = await mount({
    forecast: async () => ({ ...forecast, samples: 0, cached: null }),
    getSettings: async () => ({ ...config, policy: undefined }),
  })
  await user.click(await screen.findByRole('button', { name: '估算详情' }))
  const detail = screen.getByRole('dialog')
  expect(detail).toHaveTextContent(/样本不足/)
  expect(detail).toHaveTextContent(/命中率.*未知/)
  expect(detail).toHaveTextContent('未设置单价')
  expect(detail).not.toHaveTextContent('¥0')
})

it('shows live wall time, budget and game total without replacing real usage with a prediction', async () => {
  const { user } = await mount({ translate: async onProgress => {
    onProgress({ stage: 'translating', done: 7, total: 48, forecast: sample, usage })
    return new Promise(() => {})
  } })
  await user.click(button('开始汉化'))
  await user.click(button('继续'))
  const live = await screen.findByRole('region', { name: '动态估算' })
  expect(live).toHaveTextContent(/预计剩余.*1 小时 30 分.*2 小时 30 分/)
  expect(live).toHaveTextContent(/预计累计.*¥5.00.*¥5.88/)
  expect(live).toHaveTextContent('¥8.00')
  expect(live).toHaveTextContent('4,000,000')
  expect(live).toHaveTextContent(/本次.*5 次/)
  expect(screen.getByText('82%')).toBeVisible()
})

it('reports independent budget exhaustion and keeps the accepted checkpoint without auto-continuing', async () => {
  const translate = vi.fn(async () => ({ ...trial, warnings: ['试译预算已达上限，已保留草稿。'] }))
  const { user } = await mount({ translate })
  await user.click(button('试译并估算'))
  await user.click(button('开始试译'))
  expect(await screen.findByRole('dialog', { name: '试译结果' })).toHaveTextContent('试译预算已达上限，已保留草稿。')
  await user.click(button('稍后继续'))
  expect(screen.queryByRole('button', { name: '试译并估算' })).toBeNull()
  expect(button('继续汉化')).toBeEnabled()
  expect(translate).toHaveBeenCalledOnce()
})

it('includes in-flight estimates in the range once without adding reserved cost twice', async () => {
  const { user } = await mount({ translate: async onProgress => {
    onProgress({ stage: 'translating', done: 7, total: 48, forecast: sample, usage: { ...usage, pending: 1, reservedCost: 2 } })
    return new Promise(() => {})
  } })
  await user.click(button('开始汉化'))
  await user.click(button('继续'))
  const live = await screen.findByRole('region', { name: '动态估算' })
  expect(live).toHaveTextContent(/预计累计.*¥5.00.*¥5.88/)
  expect(live).toHaveTextContent('含待结算估值')
})

it('never adds incomplete historical cost to a projected total and includes wall time when pricing is incomplete', async () => {
  const { user } = await mount({ translate: async onProgress => {
    onProgress({ stage: 'translating', done: 7, total: 48, forecast: sample, usage: { ...usage, unknown: 1 } })
    return new Promise(() => {})
  } })
  await user.click(button('开始汉化'))
  await user.click(button('继续'))
  const live = await screen.findByRole('region', { name: '动态估算' })
  expect(live).toHaveTextContent(/本次已用.*秒/)
  expect(live).toHaveTextContent(/剩余费用.*¥4.00.*¥4.88/)
  expect(live).not.toHaveTextContent('¥5.88')
})

it('uses only a fresh expert draft and does not publish even if every batch was sampled', async () => {
  const translate = vi.fn(async () => ({ ...expert, calibration: true, done: 48, stage: 'translating', forecast: { ...sample, remaining: 0 } }))
  const publish = vi.fn()
  const { user } = await mount({ translate, publish })
  await user.click(button('专家'))
  await user.click(button('进入专家工作区'))
  await user.click(button('试译并估算'))
  await user.click(button('开始试译'))
  expect(translate).toHaveBeenCalledWith(expect.any(Function), expert.options, true, expect.objectContaining({ batches: 6 }))
  await user.click(button('稍后继续'))
  expect(publish).not.toHaveBeenCalled()
  expect(button('生成补丁')).toBeDisabled()
  expect(button('继续翻译')).toBeEnabled()
})
