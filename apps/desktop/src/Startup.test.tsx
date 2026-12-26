import { act, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { expect, it, vi } from 'vitest'
import App from './App'
import { bridge, type Bridge, type Game, type Settings, type Task } from './bridge'
import { initialOptions } from './Modes'

const model: Settings = {
  configured: true, hasKey: true, rememberKey: false,
  model: 'first', baseUrl: 'https://first.example/v1',
}
const estimate = { requests: 4, tokens: 650, input: 500, output: 150, seconds: 60, problem: '' }
const game: Game = {
  name: 'Train', path: 'D:\\Games\\Train.exe', count: 48, installed: false, warnings: [],
  compatibility: {
    level: 'ok', engine: '8.6.2', version: '1.2', title: '夜行列车', canLaunch: true,
    occurrences: 50, unique: 48, excluded: [], checks: [],
    estimates: { fast: estimate, quality: estimate, expert: estimate },
  },
}
const button = (name: string | RegExp) => screen.getByRole('button', { name })

function mount(overrides: Partial<Bridge>) {
  let drop!: (path: string) => void
  const api: Bridge = {
    ...bridge,
    getSettings: async () => model,
    onDrop: async listen => { drop = listen; return () => {} },
    chooseGame: async () => game.path,
    scan: async () => game,
    memorySources: async () => [],
    analyze: async () => ({ terms: [], world: '' }),
    uninstall: async () => {},
    tasks: async () => [],
    saveSettings: async input => ({ ...model, model: input.model, baseUrl: input.baseUrl }),
    ...overrides,
  }
  render(<App api={api} />)
  return { user: userEvent.setup(), drop: (path = game.path) => act(async () => drop(path)) }
}

it.each(['重新扫描', '选择游戏', '拖入'])('recovers via %s after a failed uninstall rescan from quality preferences', async action => {
  const scan = vi.fn<Bridge['scan']>().mockResolvedValueOnce({ ...game, installed: true })
    .mockRejectedValueOnce(new Error('游戏文件暂时不可读取')).mockResolvedValue(game)
  const translate = vi.fn()
  const { user, drop } = mount({ scan, translate })
  await drop()
  await user.click(button('质量'))
  await user.click(button('AI 分析游戏'))
  expect(button('重新分析')).toBeVisible()
  await user.click(button('卸载汉化'))
  await user.click(button('确认卸载'))
  expect(await screen.findByRole('alert')).toHaveTextContent(/已卸载.*刷新失败/)
  if (action === '拖入') await drop()
  else await user.click(button(action))
  expect(scan).toHaveBeenCalledTimes(3)
  expect(screen.getByText('Train')).toBeVisible()
  expect(screen.queryByRole('button', { name: '重新分析' })).toBeNull()
  expect(translate).not.toHaveBeenCalled()
})

it.each([
  ['Base URL', 'https://second.example/v1'],
  ['模型名称', 'new-model'],
])('requires fresh consent for %s after an approved analysis', async (field, value) => {
  const translate = vi.fn()
  const { user, drop } = mount({ translate, scan: async () => ({ ...game, compatibility: {
    ...game.compatibility!, level: 'warning', checks: [{ level: 'warning', label: '字体', detail: '需核对字体' }],
  } }) })
  await drop()
  await user.click(button('质量'))
  await user.click(button('AI 分析游戏'))
  await user.click(button('继续'))
  await user.click(button('设置'))
  const input = screen.getByLabelText(field)
  await user.clear(input)
  await user.type(input, value)
  await user.click(button('保存设置'))
  await user.click(button('开始汉化'))
  expect(translate).not.toHaveBeenCalled()
  const dialog = screen.getByRole('dialog', { name: '确认预检提示' })
  expect(dialog).toHaveTextContent(value)
  await user.click(within(dialog).getByRole('button', { name: '取消' }))
  expect(translate).not.toHaveBeenCalled()
})

const progress: Task = {
  options: { ...initialOptions('quality'), style: '轻小说风格' }, stage: 'translating',
  done: 21, total: 48, installed: false, flagged: 0, compatible: true, sourceMatches: true,
  promptMatches: true, promptVersion: '1',
}

it('surfaces the only compatible unfinished mode and waits for explicit resume', async () => {
  const analyze = vi.fn()
  const translate = vi.fn<Bridge['translate']>().mockRejectedValue(new Error('无法连接模型服务，请检查地址和网络'))
  const { drop, user } = mount({ analyze, translate, scan: async () => ({
    ...game, tasks: [progress, { ...progress, options: initialOptions('fast'), compatible: false }],
  }), tasks: async () => [progress] })
  await drop()
  expect(button('质量')).toHaveAttribute('aria-pressed', 'true')
  expect(button('继续汉化')).toBeEnabled()
  expect(translate).not.toHaveBeenCalled()
  await user.click(button('继续汉化'))
  expect(translate).toHaveBeenCalledExactlyOnceWith(expect.any(Function), progress.options, true)
  expect(analyze).not.toHaveBeenCalled()
  expect(await screen.findByRole('alert')).toHaveTextContent(/网络.*继续汉化/)
  expect(button('继续汉化')).toBeEnabled()
})

it('selects the only unfinished mode after a failed initial read recovers, without starting it', async () => {
  const translate = vi.fn<Bridge['translate']>()
  const { user, drop } = mount({
    scan: async () => ({ ...game, tasks: [], tasksUnavailable: true }),
    tasks: async () => [progress],
    translate,
  })
  await drop()
  expect(button('开始汉化')).toBeDisabled()
  await user.click(button('重试读取'))
  expect(button('质量')).toHaveAttribute('aria-pressed', 'true')
  expect(button('继续汉化')).toBeEnabled()
  expect(translate).not.toHaveBeenCalled()
})

it('preserves an explicit mode selection when retrying the initial task read', async () => {
  const { user, drop } = mount({
    scan: async () => ({ ...game, tasks: [], tasksUnavailable: true }),
    tasks: async () => [progress],
  })
  await drop()
  await user.click(button('专家'))
  await user.click(button('重试读取'))
  expect(button('专家')).toHaveAttribute('aria-pressed', 'true')
  await waitFor(() => expect(button('进入专家工作区')).toBeEnabled())
  expect(button('质量')).toHaveTextContent(/已保存.*21/)
})

it('keeps settings locked until saved tasks are checked against the new model', async () => {
  let loaded!: (tasks: Task[]) => void
  const pending = new Promise<Task[]>(resolve => { loaded = resolve })
  const { user, drop } = mount({
    scan: async () => ({ ...game, tasks: [progress] }),
    tasks: () => pending,
  })
  await drop()
  expect(button('继续汉化')).toBeEnabled()
  await user.click(button('设置'))
  await user.type(screen.getByLabelText('模型名称'), '-new')
  await user.click(button('保存设置'))
  expect(screen.getByLabelText('模型名称')).toBeDisabled()
  await user.keyboard('{Escape}')
  expect(screen.getByRole('dialog', { name: '模型设置' })).toBeVisible()
  await act(async () => loaded([{ ...progress, compatible: false }]))
  expect(screen.queryByRole('dialog', { name: '模型设置' })).toBeNull()
  expect(screen.queryByRole('button', { name: '继续汉化' })).toBeNull()
  expect(screen.getByText(/模型已变化/)).toBeVisible()
})

it('leaves the choice to the player when more than one saved mode can resume', async () => {
  const translate = vi.fn()
  const { drop } = mount({ translate, scan: async () => ({
    ...game, tasks: [progress, { ...progress, options: initialOptions('fast') }],
  }) })
  await drop()
  expect(button('快速')).toHaveAttribute('aria-pressed', 'true')
  expect(button('质量')).toHaveTextContent(/已保存.*21/)
  expect(translate).not.toHaveBeenCalled()
})

it.each([['quality', '质量'], ['expert', '专家']] as const)(
  'marks a %s draft from an older template before the player selects that mode', async (mode, label) => {
    const translate = vi.fn()
    const analyze = vi.fn()
    const saved = { ...progress, options: initialOptions(mode), compatible: false, promptMatches: false }
    const { user, drop } = mount({ translate, analyze, scan: async () => ({ ...game, tasks: [saved] }) })
    await drop()
    expect(button('快速')).toHaveAttribute('aria-pressed', 'true')
    expect(button(label)).toHaveTextContent(/模板已更新.*旧稿 21/)
    await user.click(button(label))
    expect(screen.getByText(/提示词模板已更新/)).toBeVisible()
    expect(screen.queryByRole('button', { name: '继续汉化' })).toBeNull()
    expect(translate).not.toHaveBeenCalled()
    expect(analyze).not.toHaveBeenCalled()
  },
)

it('keeps the original network error and the task read error and retries only the read', async () => {
  const tasks = vi.fn<Bridge['tasks']>().mockRejectedValueOnce(new Error('数据库被占用'))
    .mockResolvedValue([{ ...progress, options: initialOptions('fast') }])
  const translate = vi.fn<Bridge['translate']>().mockRejectedValue(new Error('无法连接模型服务，请检查地址和网络'))
  const { user, drop } = mount({ tasks, translate })
  await drop()
  await user.click(button('开始汉化'))
  const alert = await screen.findByRole('alert')
  expect(alert).toHaveTextContent('无法连接模型服务')
  expect(alert).toHaveTextContent('数据库被占用')
  expect(alert).not.toHaveTextContent('请退出游戏')
  expect(button('开始汉化')).toBeDisabled()
  await user.click(button('重试读取'))
  expect(button('继续汉化')).toBeEnabled()
  expect(button('快速')).toHaveTextContent(/已保存.*21/)
  expect(translate).toHaveBeenCalledTimes(1)
})

it.each([
  ['模型服务返回 HTTP 401', '检查设置', 'API Key'],
  ['模型服务返回 HTTP 403', '检查设置', 'API Key'],
  ['剩余预算不足以覆盖下一次模型请求', '查看预算', 'Token 上限'],
])('offers local help for %s without sending another request', async (message, action, field) => {
  const translate = vi.fn<Bridge['translate']>().mockRejectedValue(new Error(message))
  const { user, drop } = mount({ translate })
  await drop()
  await user.click(button('开始汉化'))
  const alert = await screen.findByRole('alert')
  await user.click(within(alert).getByRole('button', { name: action }))
  expect(screen.getByLabelText(field)).toBeVisible()
  await user.keyboard('{Escape}')
  expect(screen.getByText('Train')).toBeVisible()
  expect(translate).toHaveBeenCalledTimes(1)
})

it('shows that scanning and patch installation are local before setting up a key', async () => {
  const translate = vi.fn()
  const analyze = vi.fn()
  const { user } = mount({ translate, analyze, getSettings: async () => ({
    configured: false, hasKey: false, rememberKey: false, baseUrl: '', model: '',
  }) })
  expect(await screen.findByText(/本机扫描.*无需 API/)).toBeVisible()
  expect(button('导入补丁')).toBeEnabled()
  await user.click(button('选择游戏'))
  expect(screen.getByText('Train')).toBeVisible()
  // The game title appears before the asynchronous local memory check settles.
  await waitFor(() => expect(button('配置 API')).toBeEnabled())
  expect(translate).not.toHaveBeenCalled()
  expect(analyze).not.toHaveBeenCalled()
})
