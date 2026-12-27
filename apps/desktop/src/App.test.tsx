import { act, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { expect, it, vi } from 'vitest'
import type { Bridge, Game, MemoryPreview, MemorySource, Options, Progress, Row, ScanProgress, Settings, Task } from './bridge'
import App from './App'
import { bridge } from './bridge'

const model: Settings = {
  configured: true, hasKey: true, rememberKey: false,
  model: 'demo-zh', baseUrl: 'https://mock.example/v1',
}
const game: Game = {
  name: 'NightTrain', path: 'D:\\游戏\\NightTrain', count: 48,
  installed: false, warnings: [], tokens: 1234, candidateCount: 25, analysisCalls: 3,
}
const fast: Options = {
  mode: 'fast', style: '自然流畅', world: '', terms: [], prompt: '',
  budget: 4096, batchSize: 24, concurrency: 2, review: false, polish: false, rules: [], examples: true,
  memory: false, memoryNotes: [], warmup: true, reuse: true,
  sharedUi: true, references: false, memorySource: '', compactContext: true, semanticReview: true,
}
const paused: Task = { options: fast, done: 24, total: 48, installed: false, flagged: 0, compatible: true, sourceMatches: true, promptMatches: true, promptVersion: '0.4.1' }
it('checks the installed patch locally, confirms a paid pass once, then replays', async () => {
  const checks = {
    total: 48, missingKeys: 0, supplemental: 3, fallbacks: 2, uncertain: 1, uncheckedFonts: 0,
    note: '', unmatched: 0, ticket: 'one', repairable: 1,
    playback: { complete: true, menu: true, input: true, opening: true, dialogue: true, layouts: 20,
      missing: 0, italic: 0, missingChars: '' },
  }
  const inspectIntegrity = vi.fn().mockResolvedValueOnce(checks)
    .mockResolvedValueOnce({ ...checks, repairable: 0, ticket: '' })
  const repairVisible = vi.fn().mockResolvedValue(1)
  const { user, drop } = mount({ inspectIntegrity, repairVisible })
  await drop()
  await user.click(button('开始汉化'))
  await waitFor(() => expect(inspectIntegrity).toHaveBeenCalledWith('fast'))
  await user.click(button(/完整性检查/))
  expect(screen.getByText(/新增 3 条/)).toBeVisible()
  expect(screen.getByText(/未走到的分支/)).toBeVisible()
  await user.click(button('自动补译并复测'))
  expect(repairVisible).not.toHaveBeenCalled()
  expect(screen.getByText(/调用.*demo-zh/)).toBeVisible()
  await user.click(button('确认补译 1 条'))
  await waitFor(() => expect(repairVisible).toHaveBeenCalledWith('one'))
  expect(inspectIntegrity).toHaveBeenCalledTimes(2)
  expect(await screen.findByText(/已补译 1 条/)).toBeVisible()
  expect(screen.queryByRole('button', { name: '自动补译并复测' })).not.toBeInTheDocument()
})

it('keeps installed patches usable when a renderer is missing and never calls this a pass', async () => {
  const inspectIntegrity = vi.fn().mockResolvedValue({
    total: 48, missingKeys: 3, supplemental: 3, fallbacks: 2, uncertain: 0, uncheckedFonts: 0,
    note: '未找到可信 SDK', playback: null, unmatched: 0, ticket: '', repairable: 0,
  })
  const { user, drop } = mount({ inspectIntegrity })
  await drop()
  await user.click(button('开始汉化'))
  await user.click(await screen.findByRole('button', { name: /完整性检查.*待处理/ }))
  expect(screen.getByText(/未找到可信 SDK/)).toBeVisible()
  expect(screen.getByText(/缺少 3 条/)).toBeVisible()
  expect(screen.queryByText('抽查通过')).not.toBeInTheDocument()
  await user.click(button('关闭'))
  expect(button('汉化其他游戏')).toBeEnabled()
})

const suggestion = {
  source: 'Aoi', target: '葵', alternatives: ['小葵', '青井'], kind: 'character' as const, note: '隐藏身份，语气冷淡',
}
const analysis = { terms: [suggestion], world: '故事结局' }
const expertOptions = { ...fast, mode: 'expert' as const, concurrency: 1, memory: true }
const project = { ...paused, options: expertOptions, done: 0 }
const firstRow: Row = {
  id: 0, scene: '序章', speaker: 'Aoi', source: 'Yes, [player]!', target: '', locked: false,
  issue: '人名待核对', ambiguous: true, originalTarget: '',
}

const refused = { ...paused, done: 48, installed: true, stage: 'complete', refused: 1, flagged: 1 }
const retained = { ...firstRow, target: firstRow.source, issue: '模型拒译，保留原文' }
const corrected = { ...refused, refused: 0, flagged: 0, installed: false }
const failure = { ...retained, issue: '格式未修复，保留原文' }
const unresolved = { ...refused, recovery: { repaired: 3, queued: 0, unresolved: 1, waitSeconds: 0 } }

it('confirms the selected paid repair, refreshes an unresolved row, and keeps republishing separate', async () => {
  const retryRepair = vi.fn<Bridge['retryRepair']>()
    .mockResolvedValueOnce({ ...unresolved, usage })
    .mockResolvedValueOnce({ ...corrected, usage })
  const publishRepairs = vi.fn()
  const refusedRows = vi.fn(async () => ({ rows: [failure], total: 1 }))
  const { user, drop } = mount({ retryRepair, publishRepairs, refusedRows, translate: async () => ({
    ...unresolved, warnings: ['1 条模型拒译或格式未修复，暂时保留原文或已有译文，可稍后手动处理。'],
  }) })
  await drop()
  await user.click(button('开始汉化'))
  expect(screen.getByText('自动修复 3 条')).toBeVisible()
  expect(screen.getByText('保留原文 1 条')).toBeVisible()
  expect(screen.queryByText(/模型拒译/)).not.toBeInTheDocument()
  await user.click(button(/处理异常.*1/))
  expect(screen.getByText(failure.issue)).toBeVisible()
  await user.type(screen.getByLabelText('译文'), '！')
  expect(button('AI 补译本条')).toBeDisabled()
  await user.click(button('还原'))
  await user.click(button('AI 补译本条'))
  expect(screen.getByRole('dialog')).toHaveTextContent(model.baseUrl)
  expect(screen.getByRole('dialog')).toHaveTextContent(/可能计费/)
  await user.click(button('取消'))
  expect(retryRepair).not.toHaveBeenCalled()
  await user.click(button('AI 补译本条'))
  await user.click(button('确认补译'))
  expect(retryRepair).toHaveBeenCalledWith('fast', failure.id)
  expect(screen.getByText(/本条仍待处理/)).toBeVisible()
  expect(refusedRows).toHaveBeenCalledTimes(2)
  await user.click(button('AI 补译本条'))
  await user.click(button('确认补译'))
  expect(screen.getByText(/所有.*均已处理/)).toBeVisible()
  expect(screen.getByText(/本游戏累计 .*Token/)).toBeInTheDocument()
  expect(retryRepair).toHaveBeenCalledTimes(2)
  expect(publishRepairs).not.toHaveBeenCalled()
  await user.click(button('重新生成补丁'))
  await user.click(button('确认生成'))
  expect(publishRepairs).toHaveBeenCalledWith('fast')
})

it('keeps offline editing when the original model is unavailable and never issues a paid request', async () => {
  const retryRepair = vi.fn()
  const { user, drop } = mount({ retryRepair, refusedRows: async () => ({ rows: [failure], total: 1 }),
    scan: async () => ({ ...game, tasks: [{ ...unresolved, compatible: false }], installed: true }),
  })
  await drop()
  await user.click(button(/处理异常/))
  expect(button('AI 补译本条')).toBeDisabled()
  expect(button('确认保留')).toBeEnabled()
  expect(retryRepair).not.toHaveBeenCalled()
})

it('confirms a quality repair with preflight warnings, refreshes usage on error and keeps the selected row', async () => {
  const qualityTask = { ...unresolved, options: { ...fast, mode: 'quality' as const } }
  const retryRepair = vi.fn(async () => { throw new Error('剩余预算不足') })
  const compatibility: Game['compatibility'] = {
    level: 'warning', engine: '8.6', version: '1.2', title: '夜行列车', canLaunch: true,
    occurrences: 65, unique: 50, excluded: ['Outside', 'Inside'], estimates: {},
    checks: [{ level: 'warning', label: '默认语言表', detail: '已排除 2 个冲突键' }],
  }
  const { user, drop } = mount({ retryRepair, refusedRows: async () => ({ rows: [failure], total: 1 }),
    getSettings: async () => ({ ...model, policy }), getUsage: async () => usage,
    scan: async () => ({ ...game, tasks: [qualityTask], installed: true, compatibility }),
  })
  await drop()
  await user.click(button('质量'))
  await user.click(button(/处理异常/))
  await user.click(button('AI 补译本条'))
  expect(screen.getByRole('dialog')).toHaveTextContent('已排除 2 个冲突键')
  expect(screen.getByRole('dialog')).toHaveTextContent('100,000 Token')
  expect(retryRepair).not.toHaveBeenCalled()
  await user.click(button('确认补译'))
  expect(retryRepair).toHaveBeenCalledWith('quality', failure.id)
  expect(screen.getByRole('alert')).toHaveTextContent(/剩余预算.*计价与预算/)
  expect(screen.getByLabelText('译文')).toHaveValue(failure.source)
  await user.click(button('AI 补译本条'))
  expect(screen.getByRole('dialog')).toHaveTextContent('本游戏累计 20,400 Token')
  expect(retryRepair).toHaveBeenCalledTimes(1)
})

it('keeps expert defaults for old tasks and saves bounded repair controls including zero', async () => {
  const saveOptions = vi.fn<Bridge['saveOptions']>(async options => ({ ...project, options }))
  const user = await openExpert({ saveOptions })
  await user.click(button('翻译配置'))
  const retries = screen.getByLabelText('修复重试次数')
  const threshold = screen.getByLabelText('熔断阈值')
  const automatic = screen.getByLabelText('自动集中补译')
  expect(retries).toHaveValue(2)
  expect(threshold).toHaveValue(3)
  expect(automatic).toBeChecked()
  await user.clear(retries)
  await user.type(retries, '3')
  expect(button('保存配置')).toBeDisabled()
  await user.clear(retries)
  await user.type(retries, '0')
  expect(retries).toHaveValue(0)
  await user.clear(threshold)
  await user.type(threshold, '1')
  expect(button('保存配置')).toBeDisabled()
  await user.type(threshold, '0')
  await user.click(automatic)
  await user.click(button('保存配置'))
  expect(saveOptions).toHaveBeenCalledWith({ ...expertOptions, repairRetries: 0, breakerThreshold: 10, autoRepair: false })
})

it('surfaces format errors together with refusals in the expert checks', async () => {
  const user = await openExpert({ prepareExpert: async () => ({ ...unresolved, options: expertOptions }) })
  expect(screen.getByText(/保留原文 1 条/)).toBeVisible()
  expect(screen.getByText(/自动修复 3 条/)).toBeVisible()
  await user.click(button('质量检查'))
  expect(screen.getByRole('option', { name: /拒译.*格式/ })).toHaveValue('refused')
})

it('flags a refusal on completion, preserves local edits on errors, and confirms before applying', async () => {
  const saveRefused = vi.fn().mockRejectedValueOnce(new Error('缺少变量')).mockResolvedValue(corrected)
  const publishRepairs = vi.fn(async () => ({ count: 48, patch: 'patch', warnings: [] }))
  const scan = vi.fn().mockResolvedValueOnce(game).mockResolvedValue({ ...game, installed: true })
  const translate = vi.fn(async () => ({ ...refused, warnings: [
    '1 条模型拒译，暂时保留原文或已有译文，可稍后手动处理。', '本机字体需要检查',
  ] }))
  const { user, drop } = mount({ scan, translate, publishRepairs, saveRefused,
    refusedRows: async () => ({ rows: [retained], total: 1 }) })
  await drop()
  await user.click(button('开始汉化'))
  expect(screen.queryByText('已翻译 48 条')).not.toBeInTheDocument()
  expect(screen.getByText('本机字体需要检查')).toBeVisible()
  expect(screen.queryByText(/可稍后手动处理/)).not.toBeInTheDocument()
  expect(screen.queryByText(/1 条待复查/)).not.toBeInTheDocument()
  await user.click(button(/处理拒译.*1/))
  expect(screen.getByText(retained.issue)).toBeVisible()
  const text = screen.getByLabelText('译文')
  await user.clear(text)
  await user.type(text, '好的')
  await user.click(button('保存译文'))
  expect(screen.getByRole('alert')).toHaveTextContent('缺少变量')
  expect(text).toHaveValue('好的')
  await user.type(text, '，[[player]！')
  await user.click(button('保存译文'))
  expect(saveRefused).toHaveBeenLastCalledWith('fast', 0, '好的，[player]！')
  expect(publishRepairs).not.toHaveBeenCalled()
  await user.click(button('重新生成补丁'))
  expect(screen.getByRole('dialog')).toHaveTextContent(/退出游戏.*替换/)
  await user.click(button('取消'))
  expect(publishRepairs).not.toHaveBeenCalled()
  await user.click(button('重新生成补丁'))
  await user.click(button('确认生成'))
  expect(publishRepairs).toHaveBeenCalledWith('fast')
  expect(scan).toHaveBeenCalledTimes(2)
  expect(translate).toHaveBeenCalledOnce()
})

it('pages through a saved quality draft without a key and lets the player keep a reviewed line', async () => {
  const task = { ...refused, options: { ...fast, mode: 'quality' as const }, refused: 21, compatible: false }
  const review = { ...firstRow, id: 42, target: '好的，[player]！', issue: '校对拒译，已保留草稿' }
  const entries = [...Array.from({ length: 20 }, (_, id) => ({ ...retained, id })), review]
  const refusedRows = vi.fn(async (_mode: string, offset: number) =>
    ({ total: entries.length, rows: entries.slice(offset, offset + 20) }))
  const saveRefused = vi.fn(async () => {
    entries.pop()
    return { ...task, installed: false, refused: 20 }
  })
  const translate = vi.fn()
  const { user, drop } = mount({ getSettings: async () => ({ ...model, configured: false }),
    scan: async () => ({ ...game, tasks: [task], installed: true }), refusedRows, saveRefused, translate })
  await drop()
  await user.click(button('质量'))
  await user.click(button(/处理拒译.*21/))
  await user.click(button('下一页'))
  expect(refusedRows).toHaveBeenLastCalledWith('quality', 20)
  expect(screen.getByText(review.issue)).toBeVisible()
  expect(screen.getByLabelText('译文')).toHaveValue(review.target)
  await user.click(button('确认保留'))
  expect(saveRefused).toHaveBeenCalledWith('quality', 42, review.target)
  expect(refusedRows).toHaveBeenLastCalledWith('quality', 0)
  expect(await screen.findByLabelText('译文')).toHaveValue(retained.target)
  await user.click(button('重新生成补丁'))
  expect(screen.getByRole('dialog')).toHaveTextContent(/20 条.*保留/)
  expect(translate).not.toHaveBeenCalled()
})

it('can publish a previously saved complete local draft after restarting without a model', async () => {
  const publishRepairs = vi.fn(async () => ({ count: 48, patch: '', warnings: [] }))
  const { drop, user } = mount({ publishRepairs, getSettings: async () => ({ ...model, configured: false }),
    scan: async () => ({ ...game, tasks: [{ ...corrected, compatible: false }] }) })
  await drop()
  expect(screen.queryByText(/请切回原模型/)).not.toBeInTheDocument()
  await user.click(button('重新生成补丁'))
  await user.click(button('确认生成'))
  expect(publishRepairs).toHaveBeenCalledWith('fast')
})

it('keeps a fully refused task available for manual work without claiming a successful installation', async () => {
  const { drop, user } = mount({ translate: async () => { throw new Error('模型拒译，未安装补丁。') },
    tasks: async () => [{ ...refused, installed: false, refused: 48 }] })
  await drop()
  await user.click(button('开始汉化'))
  expect(screen.queryByText('补丁已安装')).not.toBeInTheDocument()
  expect(button(/处理拒译.*48/)).toBeEnabled()
  expect(screen.getByRole('alert')).toHaveTextContent(/未安装/)
})

it('filters refusals independently in expert quality checks', async () => {
  const rows = vi.fn<Bridge['rows']>(async query =>
    query.filter === 'refused' ? { rows: [retained], total: 1 } : { rows: [], total: 0 })
  const editRow = vi.fn(async () => project)
  const user = await openExpert({ rows, editRow, prepareExpert: async () => ({ ...project, refused: 1 }) })
  expect(screen.getByText(/模型拒译 1 条/)).toBeVisible()
  await user.click(button('质量检查'))
  await user.selectOptions(screen.getByLabelText('筛选状态'), 'refused')
  expect(screen.getByText(retained.issue)).toBeVisible()
  expect(rows).toHaveBeenLastCalledWith(expect.objectContaining({ filter: 'refused', offset: 0 }))
  await user.click(button('确认保留'))
  expect(editRow).toHaveBeenCalledWith(retained.id, retained.target, false)
})

it('hides offline refusal repair and publication when the game source has changed', async () => {
  const { drop } = mount({ scan: async () => ({ ...game, tasks: [{ ...refused, installed: false, sourceMatches: false, compatible: false }] }) })
  await drop()
  expect(screen.queryByRole('button', { name: /处理拒译|重新生成补丁/ })).not.toBeInTheDocument()
})

it('repairs a paused refusal offline without losing the remaining task or offering premature publication', async () => {
  const translate = vi.fn()
  const { user, drop } = mount({
    scan: async () => ({ ...game, tasks: [{ ...paused, refused: 1 }] }),
    refusedRows: async () => ({ rows: [retained], total: 1 }), saveRefused: async () => paused, translate,
  })
  await drop()
  await user.click(button(/处理拒译/))
  expect(screen.getByRole('dialog')).toHaveTextContent(/任务尚未完成/)
  await user.click(button('确认保留'))
  expect(screen.queryByRole('button', { name: '重新生成补丁' })).not.toBeInTheDocument()
  await user.click(button('关闭'))
  expect(button('继续汉化')).toBeEnabled()
  expect(screen.getByText(/已保存 24 \/ 48 条/)).toBeVisible()
  expect(translate).not.toHaveBeenCalled()
})

function mount(changes: Partial<Bridge> = {}) {
  let drop!: (path: string) => void
  const api: Bridge = {
    ...bridge,
    getSettings: async () => model,
    chooseGame: async () => game.path,
    onDrop: async listen => {
      drop = listen
      return () => {}
    },
    scan: async () => game,
    inspectIntegrity: async () => ({ total: 48, missingKeys: 0, supplemental: 0, uncertain: 0, fallbacks: 0, uncheckedFonts: 0,
      playback: null, note: '', unmatched: 0, repairable: 0, ticket: '' }),
    saveSettings: async () => model,
    testConnection: async () => {},
    translate: async (_, options) => ({ ...paused, options, done: 48, installed: options.mode !== 'expert' }),
    tasks: async () => [],
    getUsage: async () => ({ ...usage, requests: 0, input: 0, output: 0, reportedInput: 0, cached: 0, cost: 0, saved: 0 }),
    resetUsage: async () => {},
    clearAnalysis: async () => false,
    memories: async () => ({ total: 0, rows: [] }),
    memorySources: async () => [],
    memoryPreview: async () => { throw new Error('未选择旧项目') },
    forgetMemory: async () => {},
    pause: async () => {},
    clearTask: async () => {},
    analyze: async () => ({ world: '', terms: [] }),
    prepareExpert: async options => ({ ...paused, options, done: 0 }),
    saveOptions: async options => ({ ...paused, options }),
    rows: async () => ({ rows: [], total: 0 }),
    scenes: async () => [],
    context: async () => [],
    editRow: async () => paused,
    retranslate: async () => paused,
    publish: async () => ({ count: 48, patch: 'game/zz_droplingo.rpy', warnings: [] }),
    exportTerms: async () => true,
    exportRules: async () => true,
    cancel: async () => {},
    uninstall: async () => {},
    openFolder: async () => {},
    ...changes,
  }
  render(<App api={api} />)
  return {
    user: userEvent.setup(),
    drop: (path = game.path) => act(async () => drop(path)),
  }
}

const button = (name: string | RegExp) => screen.getByRole('button', { name })
const importGame = async () => {
  await screen.findByText('demo-zh')
  await userEvent.click(button('选择游戏'))
  await screen.findByText(game.name)
}

async function openExpert(changes: Partial<Bridge> = {}) {
  const app = mount({
    rows: async () => ({ rows: [firstRow], total: 1 }),
    scenes: async () => ['序章', '终章'],
    context: async () => ['上一句', '下一句'],
    ...changes,
  })
  await app.drop()
  await app.user.click(button('专家'))
  await app.user.click(button('进入专家工作区'))
  await screen.findByRole('heading', { name: '专家工作区' })
  return app.user
}

const oldGame: MemorySource = {
  id: 'old-version', name: 'NightTrain 1', current: true, history: false, done: 45, total: 45,
}
const otherGame: MemorySource = { ...oldGame, id: 'other-project', name: 'SnowLine', current: false }
const changed = { ...paused, sourceMatches: false, compatible: false, done: 45, total: 45 }
const comparison: MemoryPreview = {
  reusable: 36, review: 3, modified: 2, added: 7, removed: 4, protected: 0, total: 48,
  options: { ...fast, memorySource: oldGame.id },
}

it('previews same-directory changes offline and confirms an incremental patch before using that source', async () => {
  const translate = vi.fn<Bridge['translate']>().mockResolvedValue({ ...paused, installed: true, done: 48, reused: 33 })
  const memoryPreview = vi.fn<Bridge['memoryPreview']>().mockResolvedValue(comparison)
  const { drop, user } = mount({ translate, memoryPreview, memorySources: async () => [otherGame, oldGame],
    scan: async () => ({ ...game, installed: true, tasks: [changed] }) })
  await drop()
  expect(memoryPreview).toHaveBeenCalledWith('fast', oldGame.id)
  const summary = screen.getByRole('region', { name: '版本对比' })
  for (const label of ['可复用 36', '需复查 3', '修改 2', '新增 7', '删除 4', '75%']) {
    expect(summary).toHaveTextContent(label)
  }
  expect(screen.getByLabelText(/增量翻译.*推荐/)).toBeChecked()
  await user.click(button('重新汉化'))
  expect(screen.getByRole('dialog')).toHaveTextContent(/成功后.*替换/)
  await user.click(button('取消'))
  expect(translate).not.toHaveBeenCalled()
  await user.click(button('重新汉化'))
  await user.click(button('确认增量翻译'))
  expect(translate).toHaveBeenCalledWith(expect.any(Function), comparison.options, false)
  expect(await screen.findByText(/省去 33 条初译.*68.8%/)).toBeVisible()
})

it('makes other directories opt-in and skips both local and project reuse for a full translation', async () => {
  const translate = vi.fn<Bridge['translate']>().mockResolvedValue({ ...paused, installed: true, done: 48 })
  const memoryPreview = vi.fn<Bridge['memoryPreview']>().mockResolvedValue({
    ...comparison, options: { ...fast, memorySource: otherGame.id, world: '旧版结局' },
  })
  const { drop, user } = mount({ translate, memoryPreview, memorySources: async () => [otherGame] })
  await drop()
  expect(screen.getByLabelText('关联旧项目')).toHaveValue('')
  expect(memoryPreview).not.toHaveBeenCalled()
  expect(screen.getByLabelText('复用通用界面译文')).toBeChecked()
  await user.selectOptions(screen.getByLabelText('关联旧项目'), otherGame.id)
  expect(memoryPreview).toHaveBeenCalledWith('fast', otherGame.id)
  await user.click(screen.getByLabelText('全部重译'))
  expect(screen.queryByText(/旧版结局/)).not.toBeInTheDocument()
  await user.click(button('开始汉化'))
  await user.click(button('确认全部重译'))
  expect(translate).toHaveBeenCalledWith(expect.any(Function), expect.objectContaining({
    reuse: false, references: false, memorySource: '', world: '',
  }), false)
})

it('carries over historical quality terminology and background without calling analysis or exposing spoilers', async () => {
  const options = { ...comparison.options, ...analysis, mode: 'quality' as const, memory: true, review: true }
  const translate = vi.fn<Bridge['translate']>().mockResolvedValue({ ...paused, options, installed: true, done: 48 })
  const analyze = vi.fn()
  const { drop, user } = mount({ translate, analyze,
    scan: async () => ({ ...game, tasks: [{ ...changed, options }] }),
    memorySources: async mode => mode === 'quality' ? [oldGame] : [],
    memoryPreview: async () => ({ ...comparison, options }),
  })
  await drop()
  await user.click(button('质量'))
  await user.click(screen.getByLabelText('复用通用界面译文'))
  await user.click(button('确认翻译偏好'))
  expect(screen.getByLabelText('Aoi 的译名')).toHaveValue('葵')
  expect(screen.queryByText(/故事结局|隐藏身份/)).not.toBeInTheDocument()
  await user.click(button('小葵'))
  await user.click(button('开始汉化'))
  await user.click(button('确认增量翻译'))
  expect(analyze).not.toHaveBeenCalled()
  expect(translate).toHaveBeenCalledWith(expect.any(Function), {
    ...options, sharedUi: false, terms: [{ ...suggestion, target: '小葵' }],
  }, false)
})

it('requires expert consent for sending similar old sentences and preserves locked and manual translations on update', async () => {
  const options = { ...expertOptions, ...analysis, memorySource: oldGame.id }
  const prepareExpert = vi.fn<Bridge['prepareExpert']>(async options => ({ ...project, options, done: 36, reused: 36 }))
  const { drop, user } = mount({ prepareExpert, getSettings: async () => ({ ...model, configured: false }),
    scan: async () => ({ ...game, tasks: [{ ...changed, options: expertOptions }] }),
    memorySources: async mode => mode === 'expert' ? [oldGame] : [],
    memoryPreview: async () => ({ ...comparison, protected: 5, options }),
  })
  await drop()
  await user.click(button('专家'))
  expect(await screen.findByText(/手改.*锁定.*5 条/)).toBeVisible()
  expect(screen.getByLabelText('参考相似译文')).not.toBeChecked()
  await user.click(screen.getByLabelText('参考相似译文'))
  await user.click(button('进入专家工作区'))
  expect(screen.getByRole('dialog')).toHaveTextContent(/旧.*发送/)
  expect(prepareExpert).not.toHaveBeenCalled()
  await user.click(button('确认增量翻译'))
  expect(prepareExpert).toHaveBeenCalledWith({ ...options, references: true }, false, true)
  expect(await screen.findByText(/省去 36 条初译.*75%/)).toBeVisible()
  await user.click(button('术语与角色'))
  expect(screen.getByLabelText('译名 1')).toHaveValue('葵')
})

it('keeps expert controls independent of paid review and saves the selected context and memory policy', async () => {
  const saveOptions = vi.fn<Bridge['saveOptions']>(async options => ({ ...project, options }))
  const user = await openExpert({ saveOptions })
  await user.click(button('翻译配置'))
  expect(screen.getByLabelText('AI 自动校对')).not.toBeChecked()
  for (const label of ['精简上下文', '语义检查', '复用通用界面译文']) {
    expect(screen.getByLabelText(label)).toBeChecked()
    await user.click(screen.getByLabelText(label))
  }
  await user.click(button('保存配置'))
  expect(saveOptions).toHaveBeenCalledWith({
    ...expertOptions, compactContext: false, semanticReview: false, sharedUi: false,
  })
})

it('keeps prior mode and project previews from replacing the active selection', async () => {
  let finish!: (value: MemoryPreview) => void
  const { user, drop } = mount({ memorySources: async () => [otherGame, oldGame],
    memoryPreview: async (_, id) => id === oldGame.id ? new Promise(resolve => { finish = resolve })
      : { ...comparison, options: { ...fast, memorySource: otherGame.id } },
    scan: async () => ({ ...game, tasks: [changed] }),
  })
  await drop()
  expect(button('开始汉化')).toBeDisabled()
  await user.selectOptions(screen.getByLabelText('关联旧项目'), otherGame.id)
  expect(button('开始汉化')).toBeEnabled()
  await act(async () => finish({ ...comparison, reusable: 1 }))
  expect(screen.getByRole('region', { name: '版本对比' })).toHaveTextContent('可复用 36')
  await user.click(button('质量'))
  expect(screen.queryByRole('region', { name: '版本对比' })).not.toBeInTheDocument()
  expect(screen.getByLabelText('关联旧项目')).toHaveValue('')
})

it('keeps failed previews from silently restarting and allows an offline retry', async () => {
  const updated = { ...oldGame, id: 'new-revision' }
  const memorySources = vi.fn<Bridge['memorySources']>().mockResolvedValueOnce([oldGame]).mockResolvedValue([updated])
  const memoryPreview = vi.fn<Bridge['memoryPreview']>().mockRejectedValueOnce(new Error('旧版本正在使用'))
    .mockResolvedValue({ ...comparison, options: { ...comparison.options, memorySource: updated.id } })
  const { user, drop } = mount({ memorySources, memoryPreview,
    scan: async () => ({ ...game, tasks: [changed] }) })
  await drop()
  expect(await screen.findByRole('alert')).toHaveTextContent('旧版本正在使用')
  expect(button('开始汉化')).toBeDisabled()
  await user.click(button('重试对比'))
  await waitFor(() => expect(memoryPreview).toHaveBeenLastCalledWith('fast', updated.id))
  await screen.findByRole('region', { name: '版本对比' })
  expect(button('开始汉化')).toBeEnabled()
  expect(screen.getByLabelText(/增量翻译/)).toBeChecked()
})

it('explains why protected edits can take precedence over the preview for an expert project', async () => {
  const { user, drop } = mount({ memorySources: async () => [otherGame],
    memoryPreview: async () => ({ ...comparison, protected: 3, options: { ...expertOptions, memorySource: otherGame.id } }) })
  await drop()
  await user.click(button('专家'))
  await user.selectOptions(await screen.findByLabelText('关联旧项目'), otherGame.id)
  const summary = await screen.findByRole('region', { name: '版本对比' })
  expect(summary).toHaveTextContent(/所选历史.*手改.*界面复用.*偏好/)
  expect(summary).toHaveTextContent(/优先保留.*手改.*锁定/)
})

it('does not reapply an incremental preview on resume, keeping the saved options and progress intact', async () => {
  const options = { ...fast, memorySource: otherGame.id, sharedUi: false }
  const memorySources = vi.fn<Bridge['memorySources']>().mockResolvedValue([otherGame])
  const translate = vi.fn<Bridge['translate']>().mockResolvedValue({ ...paused, options, installed: true, done: 48 })
  const { user, drop } = mount({ memorySources, translate,
    scan: async () => ({ ...game, tasks: [{ ...paused, options, reused: 12 }] }) })
  await drop()
  expect(screen.getByText(/省去 12 条初译.*25%/)).toBeVisible()
  expect(memorySources).not.toHaveBeenCalled()
  await user.click(button('继续汉化'))
  expect(translate).toHaveBeenCalledWith(expect.any(Function), options, true)
})

it('removes only the selected history after confirmation and keeps the active workspace and patch intact', async () => {
  const archive = { ...otherGame, history: true }
  const forgetMemory = vi.fn<Bridge['forgetMemory']>().mockResolvedValue(undefined)
  const clearTask = vi.fn()
  const { user, drop } = mount({ clearTask, forgetMemory, memorySources: async mode => mode === 'quality'
    ? [oldGame, ...(forgetMemory.mock.calls.length ? [] : [archive])] : [] })
  await drop()
  await user.click(button('设置'))
  await user.click(button('翻译记忆'))
  await user.selectOptions(screen.getByLabelText('记忆档位'), 'quality')
  expect(await screen.findByText(/NightTrain 1/)).toBeVisible()
  expect(screen.getAllByRole('button', { name: /删除历史/ })).toHaveLength(1)
  await user.click(button(/删除历史/))
  expect(forgetMemory).not.toHaveBeenCalled()
  await user.click(button('确认删除历史'))
  expect(forgetMemory).toHaveBeenCalledWith('quality', archive.id)
  expect(screen.queryByText(/SnowLine/)).not.toBeInTheDocument()
  expect(clearTask).not.toHaveBeenCalled()
})

it('refreshes history suggestions without overwriting inherited character names or world notes', async () => {
  const options = { ...comparison.options, ...analysis, mode: 'quality' as const, memory: true, review: true }
  const analyze = vi.fn<Bridge['analyze']>().mockResolvedValue({
    terms: [{ ...suggestion, target: '改名' }], world: '改写背景', cached: false,
  })
  const { drop, user } = mount({ analyze,
    scan: async () => ({ ...game, tasks: [{ ...changed, options }] }),
    memorySources: async mode => mode === 'quality' ? [oldGame] : [],
    memoryPreview: async () => ({ ...comparison, options }),
  })
  await drop()
  await user.click(button('质量'))
  await user.click(await screen.findByRole('button', { name: '确认翻译偏好' }))
  await user.click(button('重新分析'))
  expect(analyze).toHaveBeenCalledWith(true)
  expect(screen.getByLabelText('Aoi 的译名')).toHaveValue('葵')
  await user.click(button('显示背景'))
  expect(screen.getByText('故事结局')).toBeVisible()
})

it('detaches old revision ids and external references when rebuilding a saved expert task', async () => {
  const prior = { ...project, compatible: false, promptMatches: false,
    options: { ...expertOptions, ...analysis, memorySource: otherGame.id, references: true } }
  const prepareExpert = vi.fn<Bridge['prepareExpert']>().mockResolvedValueOnce(prior).mockResolvedValue(project)
  const user = await openExpert({ prepareExpert, scan: async () => ({ ...game, tasks: [prior] }) })
  await user.click(button('重建工作区'))
  await user.click(button('确认重建'))
  expect(prepareExpert).toHaveBeenLastCalledWith({ ...expertOptions, ...analysis }, false, true)
})

it('shows the completed task savings in settings even on the first run for a game', async () => {
  const { user, drop } = mount({ translate: async () => ({ ...paused, done: 48, installed: true, reused: 6 }) })
  await drop()
  await user.click(button('开始汉化'))
  await screen.findByText('汉化完成')
  await user.click(button('设置'))
  await user.click(button('翻译记忆'))
  expect(within(screen.getByRole('dialog')).getByText(/省去 6 条初译.*12.5%/)).toBeVisible()
})

it('respects an existing opt-out of shared UI reuse on the next same-folder update', async () => {
  const { drop } = mount({ scan: async () => ({ ...game, tasks: [{ ...changed, options: { ...fast, sharedUi: false } }] }),
    memorySources: async () => [oldGame], memoryPreview: async () => comparison })
  await drop()
  await screen.findByRole('region', { name: '版本对比' })
  expect(screen.getByLabelText('复用通用界面译文')).not.toBeChecked()
})

it('keeps a player opt-out made while memory sources are still loading', async () => {
  let finish!: (sources: MemorySource[]) => void
  const { user, drop } = mount({ memorySources: async () => new Promise(resolve => { finish = resolve }) })
  await drop()
  await user.click(screen.getByLabelText('复用通用界面译文'))
  await act(async () => finish([otherGame]))
  expect(screen.getByLabelText('复用通用界面译文')).not.toBeChecked()
})

it('shows the saved reference consent without offering to import new references after the project was opened', async () => {
  const options = { ...expertOptions, memorySource: oldGame.id, references: false }
  const user = await openExpert({ prepareExpert: async () => ({ ...project, options }) })
  await user.click(button('翻译配置'))
  expect(screen.queryByRole('checkbox', { name: '参考相似译文' })).not.toBeInTheDocument()
  expect(screen.getByText(/未启用相似译文参考/)).toBeVisible()
})

it('restores a local project with no API, validates a draft before locking, and keeps failed edits intact', async () => {
  const prepareExpert = vi.fn<Bridge['prepareExpert']>().mockResolvedValue(project)
  const editRow = vi.fn<Bridge['editRow']>()
    .mockRejectedValueOnce(new Error('译文遗漏了 [player]'))
    .mockResolvedValue({ ...project, done: 1 })
  const user = await openExpert({
    scan: async () => ({ ...game, tasks: [{ ...project, compatible: false }] }),
    prepareExpert, editRow, getSettings: async () => ({ ...model, configured: false }),
  })
  expect(prepareExpert).toHaveBeenCalledWith(expertOptions, true)
  expect(await screen.findByText('上一句')).toBeVisible()
  expect(screen.getByText('下一句')).toBeVisible()
  expect(screen.getByText('人名待核对')).toBeVisible()
  const input = screen.getByRole('textbox', { name: '译文' })
  await user.type(input, '是的')
  await user.click(screen.getByLabelText('锁定译文'))
  await user.click(button('保存译文'))
  expect(await screen.findByRole('alert')).toHaveTextContent('遗漏了')
  expect(input).toHaveValue('是的')
  await user.type(input, '，[[player]！')
  await user.click(button('保存译文'))
  expect(editRow).toHaveBeenLastCalledWith(0, '是的，[player]！', true)
  expect(button('生成补丁')).toBeDisabled()
})

it('only requests a page, virtualizes the result and resets the offset when searching or filtering', async () => {
  const many = Array.from({ length: 100 }, (_, i) => ({ ...firstRow, id: i + 1, source: 'Line ' + i }))
  const rows = vi.fn<Bridge['rows']>().mockResolvedValue({ rows: many, total: 300000 })
  const user = await openExpert({ rows })
  expect(await screen.findByText('上一句')).toBeVisible()
  expect(rows).toHaveBeenCalledWith({ filter: 'all', scene: '', query: '', offset: 0, limit: 100 })
  expect(screen.getAllByRole('checkbox').length).toBeLessThan(30)
  await user.clear(screen.getByLabelText('跳至页码'))
  await user.type(screen.getByLabelText('跳至页码'), '2999{Enter}')
  await waitFor(() => expect(rows).toHaveBeenLastCalledWith(expect.objectContaining({ offset: 299800 })))
  await user.click(button('下一页'))
  await waitFor(() => expect(rows).toHaveBeenLastCalledWith(expect.objectContaining({ offset: 299900 })))
  await user.selectOptions(screen.getByLabelText('章节'), '终章')
  await user.selectOptions(screen.getByLabelText('筛选状态'), 'flagged')
  await user.type(screen.getByRole('searchbox'), 'line{Enter}')
  await waitFor(() => expect(rows).toHaveBeenLastCalledWith({
    query: 'line', scene: '终章', filter: 'flagged', offset: 0, limit: 100,
  }))
})

it('never starts an empty expert project if reading the saved task failed, and retries offline', async () => {
  const prepareExpert = vi.fn<Bridge['prepareExpert']>().mockResolvedValue(project)
  const { user, drop } = mount({
    scan: async () => ({ ...game, installed: true, tasks: [], tasksUnavailable: true }),
    tasks: async () => [project],
    prepareExpert,
  })
  await drop()
  expect(button('重新汉化')).toBeDisabled()
  expect(button('卸载汉化')).toBeEnabled()
  expect(button('设置')).toBeEnabled()
  await user.click(button('专家'))
  expect(button('进入专家工作区')).toBeDisabled()
  expect(prepareExpert).not.toHaveBeenCalled()
  await user.click(button('重试读取'))
  await user.click(button('进入专家工作区'))
  expect(prepareExpert).toHaveBeenCalledWith(expertOptions, true)
})

it('keeps mismatched expert work intact until the user confirms rebuilding locally', async () => {
  const saved = { ...project, done: 12, compatible: false }
  const translate = vi.fn<Bridge['translate']>().mockResolvedValue(project)
  const prepareExpert = vi.fn<Bridge['prepareExpert']>().mockResolvedValueOnce(saved).mockResolvedValue(project)
  const user = await openExpert({ translate, prepareExpert, scan: async () => ({ ...game, tasks: [saved] }) })
  expect(screen.getByText(/切回原模型/)).toBeVisible()
  await user.click(await screen.findByLabelText('选择第 1 条'))
  expect(button(/重译选中/)).toBeDisabled()
  await user.click(button('重建工作区'))
  expect(prepareExpert).toHaveBeenCalledOnce()
  await user.click(button('确认重建'))
  expect(prepareExpert).toHaveBeenCalledWith(expertOptions, false, true)
  expect(translate).not.toHaveBeenCalled()
  expect(button('批量翻译')).toBeEnabled()
})

it('explains a template change separately from a model change and confirms replacement before translating', async () => {
  const saved = { ...paused, compatible: false, promptMatches: false, promptVersion: null }
  const translate = vi.fn<Bridge['translate']>().mockResolvedValue({ ...paused, installed: true, done: 48 })
  const { user, drop } = mount({ translate, scan: async () => ({ ...game, tasks: [saved] }) })
  await drop()
  expect(screen.getByText(/提示词模板已更新/)).toBeVisible()
  expect(screen.queryByText(/切回原模型/)).not.toBeInTheDocument()
  await user.click(button('开始汉化'))
  expect(translate).not.toHaveBeenCalled()
  await user.click(button('确认重新开始'))
  expect(translate).toHaveBeenCalledWith(expect.any(Function), fast, false)
})

it('permits manual review and export while requiring an explicit rebuild after a template update', async () => {
  const saved = { ...project, done: 12, compatible: false, promptMatches: false, promptVersion: null,
    options: { ...expertOptions, terms: [suggestion], memoryNotes: [{ id: 1, text: '主角是医生' }] } }
  const prepareExpert = vi.fn<Bridge['prepareExpert']>().mockResolvedValueOnce(saved).mockResolvedValue(project)
  const user = await openExpert({ prepareExpert, scan: async () => ({ ...game, tasks: [saved] }) })
  expect(screen.getByText(/提示词模板已更新/)).toBeVisible()
  expect(screen.getByLabelText('译文')).toBeEnabled()
  await user.click(button('术语与角色'))
  expect(button('AI 分析游戏')).toBeDisabled()
  expect(button('导出 JSON')).toBeEnabled()
  expect(screen.queryByText(/切回原模型/)).not.toBeInTheDocument()
  await user.click(button('译文'))
  await user.click(button('重建工作区'))
  expect(screen.getByText(/保留配置和锁定译文/)).toBeVisible()
  await user.click(button('确认重建'))
  expect(prepareExpert).toHaveBeenLastCalledWith(saved.options, false, true)
})

it('includes built-in examples by default and lets experts opt out', async () => {
  const saveOptions = vi.fn<Bridge['saveOptions']>(async options => ({ ...project, options }))
  const user = await openExpert({ saveOptions })
  await user.click(button('翻译配置'))
  expect(screen.getByText(/内置提示词/)).toBeVisible()
  expect(screen.getByText(/模板版本 0\.4\.1/)).toBeVisible()
  const examples = screen.getByLabelText('附带翻译示例')
  expect(examples).toBeChecked()
  await user.click(examples)
  await user.click(button('保存配置'))
  expect(saveOptions).toHaveBeenCalledWith({ ...expertOptions, examples: false })
})

it('sends explicit replacement permission only after confirming a changed source', async () => {
  const prepareExpert = vi.fn<Bridge['prepareExpert']>().mockResolvedValue(project)
  const options = { ...expertOptions, memoryNotes: [{ id: 3, text: '主角是医生' }] }
  const { user, drop } = mount({ prepareExpert, scan: async () => ({
    ...game, tasks: [{ ...project, options, sourceMatches: false, compatible: false }],
  }) })
  await drop()
  await user.click(button('专家'))
  await user.click(button('进入专家工作区'))
  expect(prepareExpert).not.toHaveBeenCalled()
  expect(screen.getByRole('dialog')).toHaveTextContent(/原文已变化.*清除.*手动记忆/)
  expect(screen.queryByText(/主角是医生/)).not.toBeInTheDocument()
  await user.click(button('确认重新开始'))
  expect(prepareExpert).toHaveBeenCalledWith(expertOptions, false, true)
})

it('drops old memory anchors if a refreshed workspace no longer matches the scanned script', async () => {
  const options = { ...expertOptions, memoryNotes: [{ id: 2, text: '主角是医生' }, { id: 4, text: '' }] }
  const prepareExpert = vi.fn<Bridge['prepareExpert']>().mockResolvedValue(project)
  const user = await openExpert({
    prepareExpert, tasks: async () => [{ ...project, options, sourceMatches: false, compatible: false }],
  })
  await user.click(button(model.model))
  await user.click(button('保存设置'))
  await user.click(await screen.findByRole('button', { name: '重建工作区' }))
  expect(screen.getByRole('dialog')).toHaveTextContent(/原文已变化.*清除.*手动记忆/)
  await user.click(button('确认重建'))
  expect(prepareExpert).toHaveBeenLastCalledWith(expertOptions, false, true)
})

it('only retranslates the selected unlocked rows and never installs a patch in the background', async () => {
  const retranslate = vi.fn<Bridge['retranslate']>().mockResolvedValue(project)
  const publish = vi.fn()
  const user = await openExpert({ retranslate, publish, rows: async () => ({
    total: 2, rows: [firstRow, { ...firstRow, id: 1, target: '锁定项', locked: true }],
  }) })
  expect(await screen.findByLabelText('选择第 2 条')).toBeDisabled()
  await user.click(screen.getByLabelText('选择第 1 条'))
  await user.click(button(/重译选中/))
  expect(retranslate).toHaveBeenCalledWith([0], expertOptions)
  expect(publish).not.toHaveBeenCalled()
})

it('edits settings, merges AI suggestions, and persists term and character notes only on save', async () => {
  const saveOptions = vi.fn<Bridge['saveOptions']>(async options => ({ ...project, options }))
  const analyze = vi.fn(async () => analysis)
  const user = await openExpert({ analyze, saveOptions })
  await user.click(button('翻译配置'))
  await user.type(screen.getByLabelText('自定义提示词'), '保留人名')
  for (const [name, value] of [['上下文预算', '2048'], ['每批条数', '12'], ['并发数', '2']]) {
    const input = screen.getByRole('spinbutton', { name })
    await user.clear(input)
    await user.type(input, value)
  }
  await user.click(screen.getByLabelText('AI 自动校对'))
  await user.click(button('术语与角色'))
  expect(analyze).not.toHaveBeenCalled()
  await user.click(button('AI 分析游戏'))
  await user.type(await screen.findByLabelText('角色语气与背景 1'), '，使用敬语')
  await user.click(button('添加术语'))
  await user.type(screen.getByLabelText('原文 2'), 'Sky')
  await user.type(screen.getByLabelText('译名 2'), '天空')
  await user.click(button('删除术语 2'))
  expect(saveOptions).not.toHaveBeenCalled()
  await user.click(button('保存配置'))
  expect(saveOptions).toHaveBeenCalledWith({
    ...expertOptions, prompt: '保留人名', world: '故事结局', budget: 2048, batchSize: 12, concurrency: 2,
    review: true, terms: [{ ...suggestion, note: '隐藏身份，语气冷淡，使用敬语' }],
  })
})

it('rejects duplicate glossary keys and exports the edited JSON via the native picker', async () => {
  const exportTerms = vi.fn<Bridge['exportTerms']>().mockResolvedValue(true)
  const user = await openExpert({ exportTerms })
  await user.click(button('术语与角色'))
  await user.click(button('导入 JSON'))
  const input = screen.getByLabelText('术语 JSON')
  await user.click(input)
  await user.paste(JSON.stringify([suggestion, suggestion]))
  await user.click(button('确认导入'))
  expect(await screen.findByRole('alert')).toHaveTextContent('重复')
  await user.clear(input)
  await user.paste(JSON.stringify([suggestion]))
  await user.click(button('确认导入'))
  expect(screen.getByLabelText('译名 1')).toHaveValue('葵')
  await user.click(button('导出 JSON'))
  expect(JSON.parse((screen.getByLabelText('术语 JSON') as HTMLTextAreaElement).value)).toEqual([suggestion])
  await user.click(button('另存为文件'))
  expect(exportTerms).toHaveBeenCalledWith([suggestion])
})

it('saves literal replacement rules, conditions and opt-in polish together with expert settings', async () => {
  const saveOptions = vi.fn<Bridge['saveOptions']>(async options => ({ ...project, options }))
  const user = await openExpert({ saveOptions })
  await user.click(button('翻译规则'))
  await user.click(button('添加规则'))
  expect(button('保存配置')).toBeDisabled()
  await user.click(screen.getByLabelText('启用规则 1'))
  expect(button('保存配置')).toBeEnabled()
  await user.click(screen.getByLabelText('启用规则 1'))
  await user.selectOptions(screen.getByLabelText('阶段 1'), 'pre')
  await user.type(screen.getByLabelText('查找 1'), 'A.*')
  await user.type(screen.getByLabelText('替换为 1'), 'Alice')
  await user.type(screen.getByLabelText('原文包含 1'), 'moon')
  await user.type(screen.getByLabelText('说话人 1'), 'Aoi')
  await user.click(screen.getByLabelText('启用规则 1'))
  await user.click(button('添加规则'))
  await user.click(button('删除规则 2'))
  expect(button('质量检查')).toBeDisabled()
  await user.click(button('翻译配置'))
  expect(screen.getByText(/25 个候选.*最多 3 次请求/)).toBeVisible()
  expect(screen.getByLabelText('AI 自动校对')).not.toBeChecked()
  expect(screen.getByLabelText('AI 全文精校')).not.toBeChecked()
  await user.click(screen.getByLabelText('AI 全文精校'))
  expect(screen.getByText(/精校.*额外费用/)).toBeVisible()
  await user.click(button('保存配置'))
  expect(saveOptions).toHaveBeenCalledWith({ ...expertOptions, polish: true, rules: [
    { stage: 'pre', from: 'A.*', to: 'Alice', enabled: false, sourceContains: 'moon', speaker: 'Aoi' },
  ] })
})

it('rejects malformed or oversized rule imports and exports the complete draft through the native picker', async () => {
  const exportRules = vi.fn<Bridge['exportRules']>().mockResolvedValue(true)
  const user = await openExpert({ exportRules })
  await user.click(button('翻译规则'))
  await user.click(button('导入 JSON'))
  const input = screen.getByLabelText('规则 JSON')
  const rule = { stage: 'post', from: '爱丽丝', to: '艾莉丝', enabled: true, sourceContains: '', speaker: '' }
  for (const invalid of [
    [{ ...rule, stage: 'regex' }], [{ ...rule, from: ' ' }], [{ ...rule, to: '' }],
    [{ ...rule, from: '[player]' }], [{ ...rule, to: '第1章' }], [{ ...rule, to: '换\n行' }],
    [{ ...rule, enabled: 'false' }], [{ ...rule, speaker: 'a'.repeat(129) }], Array(501).fill(rule),
  ]) {
    await user.clear(input)
    await user.paste(JSON.stringify(invalid))
    await user.click(button('确认导入'))
    expect(await screen.findByRole('alert')).toHaveTextContent(/规则/)
  }
  await user.clear(input)
  await user.paste(JSON.stringify([{ stage: 'post', from: '爱丽丝', to: '艾莉丝' }]))
  await user.click(button('确认导入'))
  expect(screen.getByLabelText('替换为 1')).toHaveValue('艾莉丝')
  await user.click(button('导出 JSON'))
  expect(JSON.parse((screen.getByLabelText('规则 JSON') as HTMLTextAreaElement).value)).toEqual([rule])
  await user.click(button('另存为文件'))
  expect(exportRules).toHaveBeenCalledWith([rule])
})

it('opens quality checks on flagged rows and lets experts search reasons and retranslate only unlocked entries', async () => {
  const rows = vi.fn<Bridge['rows']>().mockResolvedValue({ total: 3, rows: [
    firstRow, { ...firstRow, id: 1, locked: true }, { ...firstRow, id: 2 },
  ] })
  const retranslate = vi.fn<Bridge['retranslate']>().mockResolvedValue(project)
  const user = await openExpert({ rows, retranslate })
  await user.click(button('质量检查'))
  expect(rows).toHaveBeenLastCalledWith(expect.objectContaining({ filter: 'flagged', offset: 0 }))
  expect(await screen.findByText('人名待核对')).toBeVisible()
  await user.type(screen.getByRole('searchbox', { name: /问题/ }), '人名{Enter}')
  expect(rows).toHaveBeenLastCalledWith(expect.objectContaining({ filter: 'flagged', query: '人名' }))
  await user.click(button('选择本页'))
  await user.click(button(/重译选中.*2/))
  expect(retranslate).toHaveBeenCalledWith([0, 2], expertOptions)
  await user.click(button('译文'))
  expect(rows).toHaveBeenLastCalledWith(expect.objectContaining({ filter: 'all', query: '' }))
})

it('explains why a repeated line needs review even if no other diagnostic fired', async () => {
  const user = await openExpert({ rows: async () => ({ total: 1, rows: [{ ...firstRow, issue: '' }] }) })
  await user.click(button('质量检查'))
  expect(await screen.findByText(/多处.*同一译法/)).toBeVisible()
})

it('restores the previous translation as a draft and keeps its lock when explicitly saved', async () => {
  const corrected = { ...firstRow, target: '没错，[player]！', originalTarget: '是的，[player]！', locked: true }
  const editRow = vi.fn<Bridge['editRow']>().mockResolvedValue(project)
  const user = await openExpert({
    editRow, rows: async q => q.filter === 'corrected' ? { rows: [corrected], total: 1 } : { rows: [], total: 0 },
  })
  await user.click(button('质量检查'))
  await user.selectOptions(screen.getByLabelText('筛选状态'), 'corrected')
  expect(await screen.findByText(corrected.originalTarget)).toBeVisible()
  await user.click(button('还原原译文'))
  expect(screen.getByLabelText('译文')).toHaveValue(corrected.originalTarget)
  expect(editRow).not.toHaveBeenCalled()
  expect(button('翻译规则')).toBeDisabled()
  await user.click(button('保存译文'))
  expect(editRow).toHaveBeenCalledWith(0, corrected.originalTarget, true)
})

it('continues an unfinished expert polish even when every row has already been translated', async () => {
  const task = { ...project, options: { ...expertOptions, polish: true }, done: 48, stage: 'polish',
    stageDone: 7, stageTotal: 48, flagged: 2, corrected: 3 }
  const translate = vi.fn<Bridge['translate']>().mockResolvedValue({ ...task, stage: 'complete', stageDone: 48 })
  const user = await openExpert({ translate, prepareExpert: async () => task })
  expect(screen.getByText(/全文精校.*7 \/ 48/)).toBeVisible()
  expect(button('生成补丁')).toBeDisabled()
  await user.click(button('继续翻译'))
  expect(translate).toHaveBeenCalledWith(expect.any(Function), task.options, true)
  expect(button('生成补丁')).toBeEnabled()
  await user.click(button('生成补丁'))
  await user.click(button('确认生成补丁'))
  expect(await screen.findByText(/已修正 3 条/)).toBeVisible()
})

it('offers continuation if polishing is pending before the first saved polish batch', async () => {
  const task = { ...project, options: { ...expertOptions, polish: true }, done: 48, stage: 'translating' }
  await openExpert({ prepareExpert: async () => task })
  expect(button('生成补丁')).toBeDisabled()
  expect(button('继续翻译')).toBeEnabled()
  expect(screen.getByText(/关闭精校/)).toBeVisible()
})

it('caps a page selection at the backend limit even on long lists of issues', async () => {
  const rows = Array.from({ length: 100 }, (_, i) => ({ ...firstRow, id: i, locked: i === 0 }))
  const retranslate = vi.fn<Bridge['retranslate']>().mockResolvedValue(project)
  const user = await openExpert({ retranslate, rows: async () => ({ rows, total: 100 }) })
  await user.click(button('质量检查'))
  await user.click(button('选前 64 条'))
  await user.click(button(/重译选中.*64/))
  expect(retranslate).toHaveBeenCalledWith(Array.from({ length: 64 }, (_, i) => i + 1), expertOptions)
})

it('keeps expert batch output editable and requires confirmation to overwrite a published patch', async () => {
  const publish = vi.fn<Bridge['publish']>().mockResolvedValue({ count: 48, warnings: [], patch: 'patch.rpy' })
  const translate = vi.fn<Bridge['translate']>().mockResolvedValue({ ...project, done: 48 })
  const user = await openExpert({ publish, translate, scan: async () => ({ ...game, installed: true }) })
  await user.click(button('批量翻译'))
  expect(translate).toHaveBeenCalledWith(expect.any(Function), expertOptions, true)
  expect(await screen.findByRole('heading', { name: '专家工作区' })).toBeVisible()
  await user.click(button('生成补丁'))
  expect(publish).not.toHaveBeenCalled()
  await user.click(button('确认生成补丁'))
  expect(await screen.findByText('汉化完成')).toBeVisible()
  expect(publish).toHaveBeenCalledOnce()
})

it('resumes the expert batch with its saved terminology after pausing, and passes it to local retranslation', async () => {
  const options = { ...expertOptions, terms: [suggestion], budget: 1024, prompt: '保留称谓' }
  const task = { ...project, options, done: 10 }
  let stop!: () => void
  const translate = vi.fn<Bridge['translate']>()
    .mockImplementationOnce(onProgress => new Promise<Task>((_, reject) => {
      onProgress({ stage: 'translating', done: 16, total: 48 })
      stop = () => reject(new Error('已暂停汉化。'))
    }))
    .mockResolvedValue({ ...task, done: 48 })
  const retranslate = vi.fn<Bridge['retranslate']>().mockResolvedValue(task)
  const user = await openExpert({
    scan: async () => ({ ...game, tasks: [task] }), prepareExpert: async () => task, translate, retranslate,
    pause: async () => stop(), tasks: async () => [{ ...task, done: 16 }],
  })
  await user.click(button('继续翻译'))
  await user.click(button('暂停任务'))
  expect(await screen.findByText(/已校验 16 \/ 48/)).toBeVisible()
  await user.click(button('继续翻译'))
  expect(translate).toHaveBeenNthCalledWith(2, expect.any(Function), options, true)
  await user.click(await screen.findByLabelText('选择第 1 条'))
  await user.click(button(/重译选中/))
  expect(retranslate).toHaveBeenCalledWith([0], options)
})

it('defaults to quick mode and keeps game selection, mode switches and the cost estimate offline', async () => {
  const translate = vi.fn()
  const { user, drop } = mount({ translate })
  await drop()
  expect(button('快速')).toHaveAttribute('aria-pressed', 'true')
  expect(screen.getByText(/Token/)).toBeVisible()
  await user.click(button('质量'))
  expect(button('AI 分析游戏')).toBeEnabled()
  await user.click(button('专家'))
  expect(button('进入专家工作区')).toBeEnabled()
  expect(translate).not.toHaveBeenCalled()
  await user.click(button('移除'))
  await drop('D:/Other')
  expect(button('快速')).toHaveAttribute('aria-pressed', 'true')
  expect(button('开始汉化')).toBeEnabled()
})

it('offers the local editor without credentials and gates AI actions behind settings', async () => {
  const { user, drop } = mount({ getSettings: async () => ({ ...model, configured: false, hasKey: false }) })
  await drop()
  await user.click(button('质量'))
  expect(button('配置 API')).toBeEnabled()
  await user.click(button('专家'))
  expect(button('进入专家工作区')).toBeEnabled()
})

it('keeps analysis opt-in and hides spoilers while accepting alternatives and a custom name', async () => {
  const translate = vi.fn<Bridge['translate']>().mockResolvedValue({ ...paused, done: 48, installed: true })
  const analyze = vi.fn(async () => analysis)
  const { user, drop } = mount({ analyze, translate })
  await drop()
  await user.click(button('质量'))
  expect(analyze).not.toHaveBeenCalled()
  await user.click(button('AI 分析游戏'))
  expect(screen.queryByText(/隐藏身份|故事结局/)).not.toBeInTheDocument()
  await user.click(button('小葵'))
  expect(screen.getByLabelText('Aoi 的译名')).toHaveValue('小葵')
  await user.click(button('采用全部推荐'))
  const name = screen.getByLabelText('Aoi 的译名')
  expect(name).toHaveValue('葵')
  await user.clear(name)
  expect(button('开始汉化')).toBeDisabled()
  await user.type(name, '阿葵')
  await user.click(button('保留日式称谓'))
  await user.click(button('显示背景'))
  expect(screen.getByText(/隐藏身份/)).toBeVisible()
  expect(screen.getByText(/故事结局/)).toBeVisible()
  expect(translate).not.toHaveBeenCalled()
  await user.click(button('开始汉化'))
  expect(translate).toHaveBeenCalledWith(expect.any(Function), {
    ...fast, mode: 'quality', memory: true, style: '保留日式称谓', review: true,
    world: '故事结局', terms: [{ ...suggestion, target: '阿葵' }],
  }, false)
})

it('refreshes cached quality suggestions by source while keeping edits, style and hidden background', async () => {
  const moon = { ...suggestion, source: 'Moon', target: '月亮' }
  const kai = { ...suggestion, source: 'Kai', target: '凯' }
  const analyze = vi.fn<Bridge['analyze']>()
    .mockResolvedValueOnce({ ...analysis, terms: [suggestion, moon, kai], cached: true })
    .mockResolvedValueOnce({ world: '新背景', cached: false, terms: [
      { ...moon, target: '月' }, { ...suggestion, target: '苍' },
    ] })
  const translate = vi.fn<Bridge['translate']>().mockResolvedValue({ ...paused, done: 48, installed: true })
  const { user, drop } = mount({ analyze, translate })
  await drop()
  await user.click(button('质量'))
  await user.click(button('AI 分析游戏'))
  expect(analyze).toHaveBeenCalledWith(false)
  expect(screen.getByText(/已复用本地分析/)).toBeVisible()
  await user.click(button('保留日式称谓'))
  for (const [source, target] of [['Aoi', '阿葵'], ['Kai', '凯恩']]) {
    const name = screen.getByLabelText(source + ' 的译名')
    await user.clear(name)
    await user.type(name, target)
  }
  expect(screen.getByText(/可能计费/)).toBeVisible()
  await user.click(button('重新分析'))
  expect(analyze).toHaveBeenLastCalledWith(true)
  expect(screen.getByText(/已完成新分析/)).toBeVisible()
  expect(screen.getByLabelText('Aoi 的译名')).toHaveValue('阿葵')
  expect(screen.getByLabelText('Kai 的译名')).toHaveValue('凯恩')
  expect(screen.getByLabelText('Moon 的译名')).toHaveValue('月')
  expect(button('苍')).toBeEnabled()
  expect(screen.queryByText('新背景')).not.toBeInTheDocument()
  await user.click(button('开始汉化'))
  expect(translate).toHaveBeenCalledWith(expect.any(Function), expect.objectContaining({
    style: '保留日式称谓', world: '新背景', terms: expect.arrayContaining([
      expect.objectContaining({ source: 'Aoi', target: '阿葵' }),
      expect.objectContaining({ source: 'Kai', target: '凯恩' }),
    ]),
  }), false)
})

it('keeps the current quality draft when a forced analysis fails', async () => {
  const analyze = vi.fn<Bridge['analyze']>().mockResolvedValueOnce({ ...analysis, usage, cached: true })
    .mockRejectedValueOnce(new Error('模型服务限流'))
  const { user, drop } = mount({ analyze, getUsage: async () => ({ ...usage, input: 22000, cost: .05 }) })
  await drop()
  await user.click(button('质量'))
  await user.click(button('AI 分析游戏'))
  await user.click(button('小葵'))
  await user.click(button('重新分析'))
  expect(screen.getByRole('alert')).toHaveTextContent(/限流/)
  expect(screen.getByText(/本游戏累计 22,600 Token/)).toHaveTextContent('¥0.05')
  expect(screen.getByLabelText('Aoi 的译名')).toHaveValue('小葵')
  expect(screen.getByText(/已复用本地分析/)).toBeVisible()
})

it('refreshes expert usage after cancelled analysis without dropping the draft', async () => {
  const analyze = vi.fn<Bridge['analyze']>().mockResolvedValueOnce({ ...analysis, usage, cached: true })
    .mockRejectedValueOnce(new Error('已取消汉化。'))
  const user = await openExpert({ analyze, getUsage: async () => ({ ...usage, input: 23000, cost: .06 }) })
  await user.click(button('术语与角色'))
  await user.click(button('AI 分析游戏'))
  const name = screen.getByLabelText('译名 1')
  await user.clear(name)
  await user.type(name, '小葵')
  await user.click(button('重新分析'))
  expect(screen.getByRole('status')).toHaveTextContent('已取消')
  expect(screen.getByText(/本游戏累计 23,600 Token/)).toHaveTextContent('¥0.06')
  expect(screen.getByLabelText('译名 1')).toHaveValue('小葵')
})

it('keeps the original analysis failure visible if the ledger is unavailable too', async () => {
  const getUsage = vi.fn<Bridge['getUsage']>().mockRejectedValue(new Error('工作区忙'))
  const { user, drop } = mount({ getUsage, analyze: async () => { throw new Error('模型服务限流') } })
  await drop()
  await user.click(button('质量'))
  await user.click(button('AI 分析游戏'))
  expect(getUsage).toHaveBeenCalledOnce()
  expect(screen.getByRole('alert')).toHaveTextContent(/限流/)
})

it('refreshes unsaved expert suggestions without overriding hand-edited terms or background', async () => {
  const moon = { ...suggestion, source: 'Moon', target: '月亮' }
  const analyze = vi.fn<Bridge['analyze']>()
    .mockResolvedValueOnce({ ...analysis, terms: [suggestion, moon], cached: true })
    .mockResolvedValueOnce({ world: '新背景', cached: false, terms: [
      { ...suggestion, target: '苍' }, { ...moon, target: '月' },
    ] })
  const saveOptions = vi.fn<Bridge['saveOptions']>(async options => ({ ...project, options }))
  const user = await openExpert({ analyze, saveOptions })
  await user.click(button('翻译配置'))
  expect(screen.getByText(/零命中.*再.*一批/)).toBeVisible()
  await user.type(screen.getByLabelText('故事背景'), '手工背景')
  await user.click(button('AI 分析游戏'))
  expect(analyze).toHaveBeenCalledWith(false)
  expect(screen.getByText(/已复用本地分析/)).toBeVisible()
  const name = screen.getByLabelText('译名 1')
  await user.clear(name)
  await user.type(name, '阿葵')
  await user.click(button('重新分析'))
  expect(analyze).toHaveBeenLastCalledWith(true)
  expect(screen.getByText(/已完成新分析/)).toBeVisible()
  expect(screen.getByLabelText('译名 1')).toHaveValue('阿葵')
  expect(screen.getByLabelText('译名 2')).toHaveValue('月')
  expect(saveOptions).not.toHaveBeenCalled()
  await user.click(button('保存配置'))
  expect(saveOptions).toHaveBeenCalledWith(expect.objectContaining({ world: '手工背景' }))
})

it('respects explicit expert deletions even after multiple analysis refreshes', async () => {
  const analyze = vi.fn<Bridge['analyze']>()
    .mockResolvedValueOnce({ ...analysis, cached: true })
    .mockResolvedValueOnce({ terms: [], world: '另一段自动背景', cached: false })
    .mockResolvedValueOnce({ ...analysis, cached: false })
  const saveOptions = vi.fn<Bridge['saveOptions']>(async options => ({ ...project, options }))
  const user = await openExpert({ analyze, saveOptions })
  await user.click(button('术语与角色'))
  await user.click(button('AI 分析游戏'))
  await user.click(button('删除术语 1'))
  await user.click(button('翻译配置'))
  await user.clear(screen.getByLabelText('故事背景'))
  await user.click(button('重新分析'))
  await user.click(button('重新分析'))
  await user.click(button('保存配置'))
  expect(saveOptions).toHaveBeenCalledWith(expect.objectContaining({ terms: [], world: '' }))
})

it('estimates analysis before billing, counts all term types and only polishes on request', async () => {
  const terms = [suggestion, { ...suggestion, kind: 'term' as const, source: 'Moon', target: '月' }]
  const translate = vi.fn<Bridge['translate']>(async (_, options) => ({
    ...paused, options, done: 48, installed: true, corrected: 5, flagged: 2,
  }))
  const { user, drop } = mount({ analyze: async () => ({ world: '', terms }), translate })
  await drop()
  expect(screen.queryByText(/候选.*请求/)).not.toBeInTheDocument()
  await user.click(button('质量'))
  expect(screen.getByText(/25 个候选.*最多 3 次请求/)).toBeVisible()
  await user.click(button('AI 分析游戏'))
  expect(screen.getByText(/角色 1.*术语 1/)).toBeVisible()
  expect(screen.getByLabelText('AI 自动校对')).toBeChecked()
  expect(screen.getByLabelText('AI 全文精校')).not.toBeChecked()
  await user.click(screen.getByLabelText('AI 自动校对'))
  await user.click(screen.getByLabelText('AI 全文精校'))
  expect(screen.getByText(/精校.*额外费用/)).toBeVisible()
  await user.click(button('开始汉化'))
  expect(translate).toHaveBeenCalledWith(expect.any(Function),
    { ...fast, mode: 'quality', memory: true, terms, review: false, polish: true }, false)
  expect(screen.getByText(/已修正 5 条/)).toBeVisible()
  expect(screen.getByText(/2 条.*复查/)).toBeVisible()
})

it('uses stage counters after translation and can pause and resume polishing without restarting', async () => {
  const options = { ...fast, mode: 'quality' as const, review: true, polish: true }
  const saved = { ...paused, options, done: 48, stage: 'polish', stageDone: 12, stageTotal: 48, corrected: 5, flagged: 2 }
  let update!: (p: Progress) => void
  let stop!: () => void
  const translate = vi.fn<Bridge['translate']>()
    .mockImplementationOnce(report => new Promise((_, reject) => {
      update = report
      stop = () => reject(new Error('已暂停汉化。'))
    }))
    .mockResolvedValueOnce({ ...saved, stage: 'complete', installed: true })
  const { user, drop } = mount({
    translate, scan: async () => ({ ...game, tasks: [saved] }), tasks: async () => [saved], pause: async () => stop(),
  })
  await drop()
  await user.click(button('质量'))
  expect(screen.getByText(/全文精校.*12 \/ 48/)).toBeVisible()
  expect(screen.getByText(/已修正 5 条.*2 条待复查/)).toBeVisible()
  await user.click(button('继续汉化'))
  for (const [stage, title] of [['review', /自动校对/], ['consistency', /全局一致性检查/], ['polish', /全文精校/]] as const) {
    act(() => update({ stage, done: 48, total: 48, corrected: 5, flagged: 2, pipelineDone: 12, pipelineTotal: 48 }))
    expect(screen.getByRole('heading', { name: title })).toBeVisible()
    expect(screen.getByRole('progressbar')).toHaveAttribute('aria-valuenow', '25')
    expect(screen.getByText(/已修正 5 条.*2 条待复查/)).toBeVisible()
    expect(button('暂停任务')).toBeEnabled()
  }
  await user.click(button('暂停任务'))
  await user.click(button('继续汉化'))
  expect(translate).toHaveBeenLastCalledWith(expect.any(Function), options, true)
  expect(await screen.findByText('汉化完成')).toBeVisible()
})

it('can cancel analysis without losing the game or initiating translation', async () => {
  let stop!: () => void
  const analyze = () => new Promise<typeof analysis>((_, reject) => {
    stop = () => reject(new Error('已取消汉化。'))
  })
  const translate = vi.fn()
  const { user, drop } = mount({ analyze, cancel: async () => stop(), translate })
  await drop()
  await user.click(button('质量'))
  await user.click(button('AI 分析游戏'))
  await user.click(button('取消任务'))
  // Returning to the ready view refreshes local translation memory asynchronously.
  await waitFor(() => expect(button('AI 分析游戏')).toBeEnabled())
  expect(translate).not.toHaveBeenCalled()
})

it('starts with five high-priority suggestions and still adopts all hidden recommendations', async () => {
  const terms = Array.from({ length: 8 }, (_, i) => ({ ...suggestion, source: 'Name ' + i }))
  const translate = vi.fn<Bridge['translate']>().mockResolvedValue({ ...paused, done: 48, installed: true })
  const { user, drop } = mount({ translate, analyze: async () => ({ world: '', terms }) })
  await drop()
  await user.click(button('质量'))
  await user.click(button('AI 分析游戏'))
  expect(screen.getAllByLabelText(/的译名$/)).toHaveLength(5)
  await user.click(button(/展开其余/))
  await user.clear(screen.getByLabelText('Name 7 的译名'))
  await user.click(button('收起'))
  expect(button('开始汉化')).toBeDisabled()
  await user.click(button('采用全部推荐'))
  await user.click(button('开始汉化'))
  expect(translate).toHaveBeenCalledWith(expect.any(Function), expect.objectContaining({ terms }), false)
})

it('can reinstall saved translations or explicitly clear the record after uninstalling', async () => {
  const old = { ...paused, done: 48 }
  const translate = vi.fn<Bridge['translate']>().mockResolvedValue({ ...old, installed: true })
  const { user, drop } = mount({
    scan: async () => ({ ...game, installed: true, tasks: [{ ...old, installed: true }] }),
    tasks: async () => [old], translate,
  })
  await drop()
  await user.click(button('卸载汉化'))
  await user.click(button('确认卸载'))
  expect(button('删除记录')).toBeEnabled()
  await user.click(button('继续汉化'))
  expect(translate).toHaveBeenCalledWith(expect.any(Function), fast, true)
})

it.each(['fast', 'quality'] as const)('clears installed %s records independently of the patch', async mode => {
  const old = { ...paused, options: { ...fast, mode }, done: 48, installed: true }
  const uninstall = vi.fn()
  const clearTask = vi.fn()
  const { user, drop } = mount({
    scan: async () => ({ ...game, installed: true, tasks: [old] }), uninstall, clearTask,
  })
  await drop()
  expect(screen.getByText(/原文.*译文.*术语.*本机/)).toBeVisible()
  if (mode === 'quality') await user.click(button('质量'))
  await user.click(button('删除记录'))
  expect(screen.getByRole('dialog')).toHaveTextContent(/补丁不受影响/)
  await user.click(button('确认删除'))
  expect(uninstall).not.toHaveBeenCalled()
  expect(clearTask).toHaveBeenCalledWith(mode)
  expect(button('卸载汉化')).toBeEnabled()
  expect(screen.queryByRole('button', { name: '删除记录' })).not.toBeInTheDocument()
})

it('reports automatic review flags alongside successful installation and any engine warnings', async () => {
  const { user, drop } = mount({
    translate: async () => ({ ...paused, done: 48, installed: true, flagged: 2, warnings: ['字体未找到'] }),
  })
  await drop()
  await user.click(button('开始汉化'))
  expect(screen.getByText('汉化完成')).toBeVisible()
  expect(screen.getByText(/2 条.*复查/)).toBeVisible()
  expect(screen.getByText('字体未找到')).toBeVisible()
})

it('shows the configured quality stages on completion and displays the review count only once', async () => {
  const { user, drop } = mount({ translate: async (_, options) => ({
    ...paused, options, done: 48, installed: true, stage: 'complete', corrected: 3, flagged: 2,
    warnings: ['2 条建议复查，可能涉及多处语境、译名差异或原文未变。同一句原文共用一个译法。', '字体未找到'],
  }) })
  await drop()
  await user.click(button('质量'))
  await user.click(button('AI 分析游戏'))
  await user.click(screen.getByLabelText('AI 全文精校'))
  await user.click(button('开始汉化'))
  expect(screen.getAllByText(/2 条.*复查/)).toHaveLength(1)
  expect(screen.getByText(/AI 自动校对.*全局一致性检查.*AI 全文精校/)).toBeVisible()
  expect(screen.getByText(/已修正 3 条/)).toBeVisible()
  expect(screen.getByText(/同一句原文共用一个译法/)).toBeVisible()
  expect(screen.getByText('字体未找到')).toBeVisible()
})

it('dropping a file scans only its path and exposes warnings before a billable action', async () => {
  const translate = vi.fn()
  const scan = vi.fn(async () => ({ ...game, warnings: ['归档内容未覆盖'] }))
  const { drop } = mount({ scan, translate })
  expect(button('开始汉化')).toBeDisabled()
  await drop('D:\\游戏\\NightTrain\\NightTrain.exe')
  expect(scan).toHaveBeenCalledWith('D:\\游戏\\NightTrain\\NightTrain.exe', expect.any(Function))
  expect(screen.getByText(game.name)).toBeVisible()
  expect(screen.getByText(/48\s*条/)).toBeVisible()
  expect(screen.getByText(/归档内容未覆盖/)).toBeVisible()
  expect(screen.getByText(/mock\.example/)).toBeVisible()
  expect(screen.getByText(/计费|费用/)).toBeVisible()
  expect(button('开始汉化')).toBeEnabled()
  expect(translate).not.toHaveBeenCalled()
})

it('does not keep an earlier translation target selected after a rejected import', async () => {
  const chooseGame = vi.fn(async () => 'D:\\Archive')
  const scan = vi.fn().mockResolvedValueOnce(game)
    .mockRejectedValueOnce(new Error('未找到 .rpy 源脚本。'))
  const { user, drop } = mount({ scan, chooseGame })
  await drop()
  await user.click(button('移除'))
  await user.click(button('选择文件夹'))
  expect(chooseGame).toHaveBeenCalledWith(true)
  expect(await screen.findByText(/未找到 .rpy/)).toBeVisible()
  expect(screen.queryByText(game.name)).not.toBeInTheDocument()
  expect(button('开始汉化')).toBeDisabled()
})

it('retains the selected game while configuring an API, masking secrets and testing before save', async () => {
  const getSettings = async () => ({
    baseUrl: '', model: '', hasKey: false, rememberKey: false, configured: false,
  })
  const saveSettings = vi.fn(async () => model)
  const testConnection = vi.fn(async () => {})
  const { user, drop } = mount({ getSettings, testConnection, saveSettings })
  await drop()
  await user.click(button('配置 API'))
  const drawer = within(screen.getByRole('dialog'))
  await user.type(drawer.getByLabelText('Base URL'), model.baseUrl)
  await user.type(drawer.getByLabelText('模型名称'), model.model)
  const key = drawer.getByLabelText('API Key')
  expect(key).toHaveAttribute('type', 'password')
  await user.type(key, 'temp-key')
  expect(drawer.getByRole('checkbox')).not.toBeChecked()
  await user.click(button('测试连接'))
  expect(await drawer.findByText(/连接成功/)).toBeVisible()
  expect(saveSettings).not.toHaveBeenCalled()
  await user.click(button('保存设置'))
  const input = { baseUrl: model.baseUrl, model: model.model, apiKey: 'temp-key', rememberKey: false }
  expect(testConnection).toHaveBeenCalledWith(input)
  expect(saveSettings).toHaveBeenCalledWith(input)
  expect(screen.getByText(game.name)).toBeVisible()
  expect(button('开始汉化')).toBeEnabled()
  expect(screen.queryByDisplayValue('temp-key')).not.toBeInTheDocument()
})

it('does not forward a key to a different destination after the Base URL changes', async () => {
  const testConnection = vi.fn(async () => { throw new Error('远程模型服务需要 API 密钥') })
  const { user } = mount({ testConnection })
  await screen.findByText(model.model)
  await user.click(button('设置'))
  await user.type(screen.getByLabelText('API Key'), 'secret')
  await user.clear(screen.getByLabelText('Base URL'))
  await user.type(screen.getByLabelText('Base URL'), 'https://other.example/v1')
  expect(screen.getByLabelText('API Key')).toHaveValue('')
  await user.click(button('测试连接'))
  expect(await screen.findByText(/远程模型服务需要 API 密钥/)).toBeVisible()
  expect(testConnection).toHaveBeenCalledWith(expect.objectContaining({ apiKey: '' }))
})

it('shows verified progress, blocks new targets while translating and awaits cancellation', async () => {
  let update!: (p: Progress) => void
  let cancel!: () => void
  const scan = vi.fn(async () => game)
  const { user, drop } = mount({
    scan,
    translate: onProgress => new Promise<Task>((_, reject) => {
      update = onProgress
      cancel = () => reject(new Error('已取消汉化。'))
    }),
    cancel: async () => cancel(),
  })
  await importGame()
  await user.click(button('开始汉化'))
  act(() => update({ done: 24, total: 48 }))
  expect(screen.getByRole('progressbar')).toHaveAttribute('aria-valuenow', '50')
  expect(screen.getByText(/24\s*\/\s*48/)).toBeVisible()
  await drop('D:\\Other')
  expect(scan).toHaveBeenCalledTimes(1)
  await user.click(button('取消任务'))
  expect(await screen.findByText(/已取消汉化/)).toBeVisible()
  expect(button('开始汉化')).toBeEnabled()
  expect(screen.queryByRole('button', { name: '卸载汉化' })).not.toBeInTheDocument()
})

it('distinguishes install success from folder errors and requires explicit removal', async () => {
  const uninstall = vi.fn(async () => {})
  const { user } = mount({ uninstall, openFolder: async () => { throw new Error('目录不可用') } })
  await importGame()
  await user.click(button('开始汉化'))
  await user.click(await screen.findByRole('button', { name: '打开游戏目录' }))
  expect(await screen.findByText(/目录不可用/)).toBeVisible()
  await user.click(button('卸载汉化'))
  expect(uninstall).not.toHaveBeenCalled()
  await user.click(button('确认卸载'))
  await waitFor(() => expect(uninstall).toHaveBeenCalledTimes(1))
  expect(button('开始汉化')).toBeEnabled()
})

it('asks before retranslating an installed patch and preserves uninstall after a model error', async () => {
  const translate = vi.fn(async () => { throw new Error('模型服务返回 HTTP 401') })
  const { user, drop } = mount({ translate, scan: async () => ({ ...game, installed: true }) })
  await drop()
  await user.click(button('重新汉化'))
  expect(translate).not.toHaveBeenCalled()
  await user.click(button('确认重新汉化'))
  expect(await screen.findByText(/401|密钥/)).toBeVisible()
  expect(button('卸载汉化')).toBeEnabled()
  expect(translate).toHaveBeenCalledOnce()
})

it('allows removal without source or model but never starts an empty task', async () => {
  const { drop } = mount({
    scan: async () => ({ ...game, installed: true, count: 0, warnings: ['无法读取源文件'] }),
    getSettings: async () => ({ ...model, configured: false, hasKey: false }),
  })
  await drop()
  expect(screen.getByText('无法读取源文件')).toBeVisible()
  expect(button('重新汉化')).toBeDisabled()
  expect(button('卸载汉化')).toBeEnabled()
})

it('leaves progress visible until the current request finishes and forbids duplicate cancellation', async () => {
  let finish!: () => void
  const cancel = vi.fn(async () => {})
  const { user } = mount({
    translate: onProgress => new Promise<Task>((_, reject) => {
      onProgress({ done: 0, total: 48 })
      finish = () => reject(new Error('已取消汉化。'))
    }),
    cancel,
  })
  await importGame()
  await user.click(button('开始汉化'))
  await user.click(button('取消任务'))
  expect(cancel).toHaveBeenCalledOnce()
  expect(screen.getByRole('progressbar')).toBeVisible()
  expect(button(/正在取消/)).toBeDisabled()
  act(() => finish())
  expect(await screen.findByText(/已取消汉化/)).toBeVisible()
})

it('pauses separately from cancelling and resumes using the persisted options', async () => {
  let stop!: () => void
  const cancel = vi.fn()
  const translate = vi.fn<Bridge['translate']>()
    .mockImplementationOnce(onProgress => new Promise((_, reject) => {
      onProgress({ done: 24, total: 48, stage: 'translating' })
      stop = () => reject(new Error('已暂停汉化。'))
    }))
    .mockResolvedValueOnce({ ...paused, installed: true, done: 48 })
  const { user, drop } = mount({ cancel, translate, tasks: async () => [paused], pause: async () => stop() })
  await drop()
  await user.click(button('开始汉化'))
  expect(translate).toHaveBeenCalledWith(expect.any(Function), fast, false)
  await user.click(button('暂停任务'))
  expect(await screen.findByRole('status')).toHaveTextContent(/暂停/)
  expect(cancel).not.toHaveBeenCalled()
  await user.click(button('继续汉化'))
  expect(translate).toHaveBeenLastCalledWith(expect.any(Function), fast, true)
  expect(await screen.findByText('汉化完成')).toBeVisible()
})

it('recovers a previous quality task after restart without analyzing again', async () => {
  const options = { ...fast, mode: 'quality' as const, style: '轻小说风格', review: true }
  const previous = { ...paused, options }
  const translate = vi.fn<Bridge['translate']>().mockResolvedValue({ ...previous, done: 48, installed: true })
  const analyze = vi.fn()
  const { user, drop } = mount({ translate, analyze, scan: async () => ({ ...game, tasks: [previous] }) })
  await drop()
  await user.click(button('质量'))
  await user.click(button('继续汉化'))
  expect(translate).toHaveBeenLastCalledWith(expect.any(Function), options, true)
  expect(analyze).not.toHaveBeenCalled()
})

it('opens a legacy expert draft with no rules and no new billable stages enabled', async () => {
  const options = { mode: 'expert', style: '自然流畅', world: '', terms: [], prompt: '',
    budget: 4096, batchSize: 24, concurrency: 1, review: false, examples: true } as unknown as Options
  const prepareExpert = vi.fn<Bridge['prepareExpert']>().mockResolvedValue({ ...project, options })
  const user = await openExpert({ prepareExpert, scan: async () => ({ ...game, tasks: [{ ...project, options }] }) })
  expect(prepareExpert).toHaveBeenCalledWith(expertOptions, true)
  await user.click(button('翻译规则'))
  expect(button('导出 JSON')).toBeDisabled()
  await user.click(button('翻译配置'))
  expect(screen.getByLabelText('AI 全文精校')).not.toBeChecked()
})

it('never silently discards an incompatible task or resumes it', async () => {
  const clearTask = vi.fn()
  const translate = vi.fn()
  const { user, drop } = mount({ clearTask, translate, scan: async () =>
    ({ ...game, tasks: [{ ...paused, compatible: false }] }) })
  await drop()
  expect(screen.queryByRole('button', { name: '继续汉化' })).not.toBeInTheDocument()
  await user.click(button('删除记录'))
  expect(clearTask).not.toHaveBeenCalled()
  await user.click(button('确认删除'))
  expect(clearTask).toHaveBeenCalledWith('fast')
  expect(translate).not.toHaveBeenCalled()
})

it('shows help without losing game selection and blocks drops while a modal is open', async () => {
  const scan = vi.fn(async () => game)
  const { user, drop } = mount({ scan })
  await drop()
  await user.click(button('使用帮助'))
  expect(within(screen.getByRole('dialog')).getByText(/\.rpy\b/)).toBeVisible()
  expect(screen.getByRole('dialog')).toHaveTextContent('RPA-3.0')
  expect(screen.getByRole('dialog')).toHaveTextContent('RPC2')
  await drop('D:/Other')
  await user.keyboard('{Escape}')
  expect(screen.getByText(game.name)).toBeVisible()
  expect(scan).toHaveBeenCalledOnce()
})

it('locks the file picker and stale drop callbacks during a pending scan', async () => {
  let complete!: (value: Game) => void
  const scan = vi.fn(() => new Promise<Game>(resolve => { complete = resolve }))
  const { drop } = mount({ scan })
  await drop()
  await drop('D:/Another.exe')
  expect(scan).toHaveBeenCalledOnce()
  expect(screen.queryByRole('button', { name: '开始汉化' })).not.toBeInTheDocument()
  expect(button('取消扫描')).toBeDisabled()
  await act(async () => complete(game))
  expect(screen.getByText(game.name)).toBeVisible()
  expect(screen.queryByText(/RPA 归档|编译脚本/)).not.toBeInTheDocument()
})

it('reports each local scan stage separately and shows archive and compiled counts after import', async () => {
  let complete!: (value: Game) => void
  let update!: (progress: ScanProgress) => void
  const translate = vi.fn()
  const { drop } = mount({
    scan: (_, onProgress) => new Promise<Game>(resolve => {
      complete = resolve
      update = onProgress
    }),
    translate,
  })
  await drop()
  expect(screen.getByRole('heading', { name: '正在分析游戏资源' })).toBeVisible()
  expect(button('设置')).toBeDisabled()
  expect(button('取消扫描')).toBeDisabled()
  act(() => update({ stage: 'archives', done: 0, total: 0 }))
  expect(screen.getByRole('progressbar', { name: '读取归档' })).not.toHaveAttribute('aria-valuenow')
  expect(button('取消扫描')).toBeEnabled()
  act(() => update({ stage: 'archives', done: 1, total: 2 }))
  expect(screen.getByRole('progressbar', { name: '读取归档' })).toHaveAttribute('aria-valuenow', '50')
  expect(screen.getByText(/1\s*\/\s*2/)).toBeVisible()
  act(() => update({ stage: 'scripts', done: 2, total: 8 }))
  expect(screen.getByRole('progressbar', { name: '解析脚本' })).toHaveAttribute('aria-valuenow', '25')
  act(() => update({ stage: 'extract', done: 8, total: 8 }))
  expect(screen.getByRole('progressbar', { name: '提取文本' })).toHaveAttribute('aria-valuenow', '100')
  await act(async () => complete({ ...game, archives: 2, compiled: 8 }))
  expect(screen.getByText(/2 个 RPA 归档/)).toBeVisible()
  expect(screen.getByText(/8 个编译脚本/)).toBeVisible()
  expect(button('开始汉化')).toBeEnabled()
  expect(translate).not.toHaveBeenCalled()
})

it('waits for scan cancellation before accepting another game and ignores late progress', async () => {
  let finish!: () => void
  let late!: (p: ScanProgress) => void
  const cancel = vi.fn(async () => {})
  const scan = vi.fn<Bridge['scan']>()
    .mockImplementationOnce((_, progress) => new Promise<Game>((_, reject) => {
      late = progress
      progress({ stage: 'scripts', done: 1, total: 6 })
      finish = () => reject(new Error('已取消扫描。'))
    }))
    .mockImplementationOnce((_, progress) => new Promise<Game>(() => {
      progress({ stage: 'archives', done: 0, total: 3 })
    }))
  const { drop, user } = mount({ scan, cancel })
  await drop()
  await user.click(button('取消扫描'))
  expect(cancel).toHaveBeenCalledOnce()
  expect(button(/正在取消/)).toBeDisabled()
  await drop('D:/Other')
  expect(scan).toHaveBeenCalledOnce()
  await act(async () => finish())
  expect(screen.getByRole('status')).toHaveTextContent('已取消扫描。')
  expect(screen.queryByRole('alert')).not.toBeInTheDocument()
  await drop('D:/Other')
  act(() => late({ stage: 'scripts', done: 6, total: 6 }))
  expect(screen.getByRole('progressbar', { name: '读取归档' })).toHaveAttribute('aria-valuenow', '0')
  expect(button('取消扫描')).toBeEnabled()
})

it('a broken archive cannot start translation, can be rescanned and never gets a model error hint', async () => {
  const scan = vi.fn<Bridge['scan']>()
    .mockRejectedValueOnce(new Error('assets.rpa 归档格式错误。'))
    .mockResolvedValueOnce({ ...game, compiled: 2 })
  const { drop, user } = mount({ scan })
  await drop()
  expect(screen.getByRole('alert')).toHaveTextContent('assets.rpa 归档格式错误。')
  expect(screen.getByRole('alert')).not.toHaveTextContent(/JSON|模型/)
  expect(button('开始汉化')).toBeDisabled()
  await user.click(button('重新扫描'))
  expect(scan).toHaveBeenLastCalledWith(game.path, expect.any(Function))
  expect(screen.getByText(/2 个编译脚本/)).toBeVisible()
  expect(screen.queryByText(/0 个 RPA 归档/)).not.toBeInTheDocument()
  await waitFor(() => expect(button('开始汉化')).toBeEnabled())
})

it('saves a remembered key only on explicit opt-in and does not reveal it on reopening', async () => {
  const saveSettings = vi.fn(async () => ({ ...model, rememberKey: true }))
  const { user } = mount({ saveSettings })
  await screen.findByText(model.model)
  await user.click(button('设置'))
  await user.type(screen.getByLabelText('API Key'), 'new-key')
  await user.click(screen.getByRole('checkbox'))
  await user.click(button('保存设置'))
  expect(saveSettings).toHaveBeenCalledWith(expect.objectContaining({ rememberKey: true, apiKey: 'new-key' }))
  await user.click(button('设置'))
  expect(screen.getByLabelText('API Key')).toHaveValue('')
  expect(screen.getByRole('checkbox')).toBeChecked()
})

it('keeps valid settings after dismissing an edited draft', async () => {
  const saveSettings = vi.fn()
  const { user } = mount({ saveSettings })
  await screen.findByText(model.model)
  await user.click(button('设置'))
  await user.clear(screen.getByLabelText('模型名称'))
  await user.type(screen.getByLabelText('模型名称'), 'unfinished')
  await user.keyboard('{Escape}')
  expect(screen.getByText(model.model)).toBeVisible()
  expect(saveSettings).not.toHaveBeenCalled()
})

it('keeps the scanner usable if reading a broken preference file fails', async () => {
  const { drop } = mount({ getSettings: async () => { throw new Error('配置文件损坏') } })
  expect(await screen.findByText(/配置文件损坏/)).toBeVisible()
  await drop()
  expect(screen.getByText(game.name)).toBeVisible()
  expect(button('配置 API')).toBeEnabled()
})

const policy = { inputPrice: 2, cachedPrice: .2, outputPrice: 8, tokenLimit: 100000, costLimit: 5 }
const usage = {
  requests: 11, input: 19800, output: 600, cached: 8000, reportedInput: 10000,
  unknown: 0, retries: 1, throttled: 1, elapsedMs: 95000, cost: .03, saved: .0144,
  reservedTokens: 0, reservedCost: 0, pending: 0, blocked: false, unpriced: 0,
}

it('v06 defaults to a warm first batch with adaptive concurrency, enabling story memory only for the richer modes', async () => {
  const translate = vi.fn<Bridge['translate']>().mockResolvedValue({ ...paused, done: 48, installed: true })
  const { user, drop } = mount({ translate })
  await drop()
  await user.click(button('开始汉化'))
  expect(translate).toHaveBeenLastCalledWith(expect.any(Function),
    expect.objectContaining({ concurrency: 2, memory: false, memoryNotes: [], warmup: true, reuse: true }), false)
  await user.click(button('汉化其他游戏'))
  await drop()
  await user.click(button('质量'))
  await user.click(button('AI 分析游戏'))
  await user.click(button('开始汉化'))
  expect(translate).toHaveBeenLastCalledWith(expect.any(Function),
    expect.objectContaining({ memory: true, concurrency: 2, reuse: true }), false)
})

it('v06 scopes cost limits to priced requests and saves explicit free cached input and token limits', async () => {
  const saveSettings = vi.fn<Bridge['saveSettings']>().mockResolvedValue(model)
  const { user } = mount({ saveSettings })
  await screen.findByText(model.model)
  await user.click(button('设置'))
  await user.click(screen.getByText('计价与预算'))
  await user.type(screen.getByLabelText('金额上限'), '5')
  expect(button('保存设置')).toBeDisabled()
  expect(screen.getByText(/请填写.*输入.*输出单价/)).toBeVisible()
  await user.type(screen.getByLabelText('普通输入单价'), '2')
  await user.type(screen.getByLabelText('缓存输入单价'), '0')
  await user.type(screen.getByLabelText('输出单价'), '8')
  await user.type(screen.getByLabelText('Token 上限'), '100000')
  await user.click(button('保存设置'))
  expect(saveSettings).toHaveBeenCalledWith(expect.objectContaining({ policy: { ...policy, cachedPrice: 0 } }))
})

it('v06 loads game usage on demand and requires confirmation before resetting across modes', async () => {
  const resetUsage = vi.fn<Bridge['resetUsage']>().mockResolvedValue(undefined)
  const getUsage = vi.fn<Bridge['getUsage']>().mockResolvedValueOnce(usage)
  const { user, drop } = mount({
    resetUsage, getUsage,
    getSettings: async () => ({ ...model, policy }),
    scan: async () => ({ ...game, usage }),
  })
  await drop()
  await user.click(button('设置'))
  await user.click(screen.getByText('计价与预算'))
  expect(getUsage).toHaveBeenCalledOnce()
  expect(screen.getByLabelText('缓存输入单价')).toHaveValue('0.2')
  expect(within(screen.getByRole('dialog')).getByText(/20,400 Token/)).toBeVisible()
  await user.click(button('清零用量'))
  expect(resetUsage).not.toHaveBeenCalled()
  expect(screen.getByText(/全部模式/)).toBeVisible()
  await user.click(button('确认清零'))
  expect(resetUsage).toHaveBeenCalledOnce()
  expect(resetUsage).toHaveBeenCalledWith(usage)
  expect(screen.getByText(/用量已清零/)).toBeVisible()
  await user.click(button('关闭'))
  expect(screen.getByText(game.name)).toBeVisible()
})

it('can remove analysis without a translation task, with confirmation and a distinct empty result', async () => {
  const clearAnalysis = vi.fn<Bridge['clearAnalysis']>().mockResolvedValueOnce(true).mockResolvedValueOnce(false)
  const resetUsage = vi.fn<Bridge['resetUsage']>()
  const clearTask = vi.fn<Bridge['clearTask']>()
  const { user, drop } = mount({ clearAnalysis, resetUsage, clearTask, getUsage: async () => usage })
  await drop()
  await user.click(button('设置'))
  await user.click(button('计价与预算'))
  await user.click(button('删除分析缓存'))
  expect(screen.getByText(/质量档和专家档共享/)).toBeVisible()
  await user.click(button('取消'))
  expect(clearAnalysis).not.toHaveBeenCalled()
  await user.click(button('删除分析缓存'))
  await user.click(button('确认删除分析缓存'))
  expect(screen.getByText(/已删除本游戏的分析缓存/)).toBeVisible()
  expect(screen.getByText(/本游戏累计 20,400 Token/)).toBeVisible()
  await user.click(button('删除分析缓存'))
  await user.click(button('确认删除分析缓存'))
  expect(screen.getByText(/本游戏没有分析缓存/)).toBeVisible()
  expect(clearAnalysis).toHaveBeenCalledTimes(2)
  expect(resetUsage).not.toHaveBeenCalled()
  expect(clearTask).not.toHaveBeenCalled()
})

it('can clear analysis after resetting the ledger and reports a busy cache honestly', async () => {
  const clearAnalysis = vi.fn<Bridge['clearAnalysis']>().mockRejectedValue(new Error('其他窗口正在使用模型'))
  const { user, drop } = mount({ clearAnalysis, getUsage: async () => usage })
  await drop()
  await user.click(button('设置'))
  await user.click(button('计价与预算'))
  await user.click(button('清零用量'))
  await user.click(button('确认清零'))
  expect(clearAnalysis).not.toHaveBeenCalled()
  await user.click(button('删除分析缓存'))
  await user.click(button('确认删除分析缓存'))
  expect(screen.getByText(/其他窗口正在使用模型/)).toBeVisible()
  expect(screen.queryByText(/已删除本游戏/)).not.toBeInTheDocument()
})

it('requires a fresh confirmation when another window adds usage before a reset', async () => {
  const current = { ...usage, requests: 12, input: 22000, unreserved: 1, unknown: 1 }
  const latest = { ...current, requests: 13, input: 24000 }
  const getUsage = vi.fn<Bridge['getUsage']>().mockResolvedValueOnce(current).mockResolvedValueOnce(latest)
  const resetUsage = vi.fn<Bridge['resetUsage']>()
    .mockRejectedValueOnce(new Error('用量已变化，请重新展开计价与预算。')).mockResolvedValueOnce(undefined)
  const { user, drop } = mount({ getUsage, resetUsage, scan: async () => ({ ...game, usage }) })
  await drop()
  await user.click(button('设置'))
  await user.click(button('计价与预算'))
  await user.click(button('清零用量'))
  await user.click(button('确认清零'))
  expect(resetUsage).toHaveBeenCalledWith(current)
  expect(screen.getByText(/用量已变化/)).toBeVisible()
  expect(screen.queryByText(/用量已清零/)).not.toBeInTheDocument()
  await user.click(button('计价与预算'))
  await user.click(button('计价与预算'))
  await user.click(button('清零用量'))
  expect(resetUsage).toHaveBeenCalledOnce()
  await user.click(button('确认清零'))
  expect(resetUsage).toHaveBeenLastCalledWith(latest)
  expect(screen.getByText(/用量已清零/)).toBeVisible()
})

it('v06 separates API hit tokens with incomplete reporting from local reuse through progress and completion', async () => {
  let finish!: (task: Task) => void
  const { user, drop } = mount({
    translate: report => new Promise(resolve => {
      finish = resolve
      report({ done: 24, total: 48, stage: 'translating', usage, reused: 6 })
    }),
    getSettings: async () => ({ ...model, policy }),
  })
  await drop()
  await user.click(button('开始汉化'))
  expect(screen.getByText(/80%.*部分/)).toBeVisible()
  expect(screen.getByText('20,400 Token')).toBeVisible()
  expect(screen.getByText('6 条')).toBeVisible()
  expect(screen.getByText(/¥0\.03/)).toBeVisible()
  await act(async () => finish({ ...paused, done: 48, installed: true, usage, reused: 8 }))
  expect(screen.getByText('8 条')).toBeVisible()
  expect(screen.getByText(/80%.*部分/)).toBeVisible()
  await user.click(screen.getByText('用量详情'))
  expect(screen.getByText(/预计节省.*0\.0144/)).toBeVisible()
  expect(screen.getByText(/8,000.*10,000/)).toBeVisible()
})

it('v06 never treats missing API metadata or prices as a zero-percent hit rate or a free translation', async () => {
  const { user, drop } = mount({
    translate: async () => ({ ...paused, done: 48, installed: true, reused: 0,
      usage: { ...usage, reportedInput: 0, cached: 0, unknown: 2, saved: 0, cost: 0, unpriced: 11 } }),
  })
  await drop()
  await user.click(button('开始汉化'))
  expect(screen.getByText('未知')).toBeVisible()
  expect(screen.queryByText(/¥/)).not.toBeInTheDocument()
  await user.click(screen.getByText('用量详情'))
  expect(screen.getByText(/2 次.*未返回.*用量/)).toBeVisible()
})

it('v06 lets the player bypass local reuse for a fresh translation of an installed game', async () => {
  const translate = vi.fn<Bridge['translate']>().mockResolvedValue({ ...paused, done: 48, installed: true })
  const { user, drop } = mount({ translate, scan: async () => ({ ...game, installed: true }) })
  await drop()
  await user.click(button('重新汉化'))
  const reuse = screen.getByLabelText('复用匹配译文（节省调用）')
  expect(reuse).toBeChecked()
  await user.click(reuse)
  await user.click(button('确认重新汉化'))
  expect(translate).toHaveBeenLastCalledWith(expect.any(Function), expect.objectContaining({ reuse: false }), false)
})

it('v06 defers expert memories until the tab opens and saves manual edits across pages without sending auto notes', async () => {
  const note = { id: 3, scene: '序章', source: 'We are cousins.', speaker: 'Aoi', text: '葵是表亲' }
  const memories = vi.fn<Bridge['memories']>(async (offset, limit) => ({
    total: limit + 1, rows: [offset ? { ...note, id: 147, text: '曾在港口见过' } : note],
  }))
  const saveOptions = vi.fn<Bridge['saveOptions']>(async options => ({ ...project, options }))
  const user = await openExpert({ memories, saveOptions, prepareExpert: async options => ({ ...project, total: 300000, options }) })
  expect(memories).not.toHaveBeenCalled()
  await user.click(button('剧情记忆'))
  expect(await screen.findByText('We are cousins.')).toBeVisible()
  expect(memories).toHaveBeenCalledWith(0, 30)
  const first = screen.getByLabelText('记忆 4')
  await user.clear(first)
  await user.type(first, '葵是主角的表姐')
  await user.click(button('下一页'))
  expect(await screen.findByLabelText('记忆 148')).toHaveValue('曾在港口见过')
  await user.clear(screen.getByLabelText('记忆 148'))
  await user.click(button('上一页'))
  expect(await screen.findByLabelText('记忆 4')).toHaveValue('葵是主角的表姐')
  await user.click(button('保存配置'))
  expect(saveOptions).toHaveBeenCalledWith(expect.objectContaining({
    memory: true, memoryNotes: [{ id: 3, text: '葵是主角的表姐' }, { id: 147, text: '' }],
  }))
})

it('v06 checks new manual memory anchors and allows turning off memory, warmup and local reuse', async () => {
  const saveOptions = vi.fn<Bridge['saveOptions']>(async options => ({ ...project, options }))
  const user = await openExpert({ saveOptions })
  await user.click(button('剧情记忆'))
  await user.type(screen.getByLabelText('译文编号'), '49')
  await user.type(screen.getByLabelText('新记忆'), '凯是船长')
  expect(button('添加记忆')).toBeDisabled()
  await user.clear(screen.getByLabelText('译文编号'))
  await user.type(screen.getByLabelText('译文编号'), '36')
  await user.click(button('添加记忆'))
  await user.click(screen.getByLabelText('启用长期记忆'))
  await user.click(button('翻译配置'))
  await user.click(screen.getByLabelText('首批缓存预热'))
  await user.click(screen.getByLabelText('复用匹配译文'))
  await user.clear(screen.getByLabelText('并发数'))
  await user.type(screen.getByLabelText('并发数'), '8')
  await user.click(button('保存配置'))
  expect(saveOptions).toHaveBeenCalledWith(expect.objectContaining({
    memory: false, memoryNotes: [{ id: 35, text: '凯是船长' }], warmup: false, reuse: false, concurrency: 8,
  }))
})


it('v06 reports wall time for newly verified lines and keeps the initial progress out of the resumed rate', async () => {
  let next!: (p: Progress) => void
  const { user, drop } = mount({
    scan: async () => ({ ...game, tasks: [paused] }),
    translate: report => new Promise(() => { next = report }),
  })
  await drop()
  await user.click(button('继续汉化'))
  const clock = vi.spyOn(performance, 'now')
  try {
    clock.mockReturnValue(5000)
    act(() => next({ done: 24, total: 48, stage: 'translating' }))
    clock.mockReturnValue(35000)
    act(() => next({ done: 30, total: 48, stage: 'translating' }))
    expect(screen.getByText(/12 条\/分钟/)).toBeVisible()
    expect(screen.getByText(/本阶段剩余约 1 分 30 秒/)).toBeVisible()
    act(() => next({ done: 48, total: 48, stage: 'polish', pipelineDone: 0, pipelineTotal: 48 }))
    expect(screen.queryByText(/本阶段剩余/)).not.toBeInTheDocument()
  } finally { clock.mockRestore() }
})


it('v06 shows analysis cost before starting the quality run and never sends the meter as an option', async () => {
  const translate = vi.fn<Bridge['translate']>().mockResolvedValue({ ...paused, done: 48, installed: true, usage })
  const { user, drop } = mount({ translate, analyze: async () => ({ ...analysis, usage }) })
  await drop()
  await user.click(button('质量'))
  await user.click(button('AI 分析游戏'))
  expect(screen.getByText(/本游戏累计 20,400 Token/)).toHaveTextContent(/80%.*¥0\.03/)
  expect(screen.queryByText(analysis.world)).not.toBeInTheDocument()
  await user.click(button('开始汉化'))
  expect(translate.mock.calls[0][1]).not.toHaveProperty('usage')
})

it('v06 points budget failures to settings without suggesting a model format error', async () => {
  const { user, drop } = mount({
    translate: async () => { throw new Error('剩余预算不足以覆盖下一次模型请求，请提高上限或停止任务。') },
  })
  await drop()
  await user.click(button('开始汉化'))
  const warning = await screen.findByRole('alert')
  expect(warning).toHaveTextContent('计价与预算')
  expect(warning).not.toHaveTextContent('JSON')
})


it('keeps live preview private until requested, freezes rows, and clears hidden text on stale updates', async () => {
  let emit!: (p: Progress) => void
  const active = vi.fn(async (_show: boolean) => {})
  const { user, drop } = mount({ setPreview: active, translate: report => {
    emit = report
    return new Promise(() => {})
  } })
  await drop()
  await user.click(button('开始汉化'))
  function send(id: number) {
    act(() => emit({ done:id, total:48, stage:'translating', preview:[
      { id, speaker:'Mia', source:'source-' + id, target:'第' + id + '句' },
    ] }))
  }
  await waitFor(() => expect(emit).toBeDefined())
  send(1)
  const privacy = () => screen.getByRole('switch', { name:'防剧透' })
  expect(privacy()).toBeChecked()
  expect(screen.queryByText('source-1')).toBeNull()
  await user.click(privacy())
  expect(active).toHaveBeenCalledWith(true)
  send(2)
  expect(await screen.findByText('第2句')).toBeVisible()
  expect(screen.getByText('Mia')).toBeVisible()
  await user.click(screen.getByRole('switch', {name:'跟随最新'}))
  send(3)
  expect(screen.queryByText('第3句')).toBeNull()
  expect(screen.getByText('第2句')).toBeVisible()
  await user.click(screen.getByRole('switch', {name:'跟随最新'}))
  expect(screen.getByText('第3句')).toBeVisible()
  await user.click(privacy())
  expect(active).toHaveBeenLastCalledWith(false)
  send(4)
  expect(screen.queryByText('Mia')).toBeNull()
  expect(screen.queryByText(/source-/)).toBeNull()
  await user.click(button('问题记录'))
  expect(screen.getByRole('progressbar', { name:'汉化进度' })).toBeVisible()
  expect(button('暂停任务')).toBeEnabled()
})

it('opts in from setup for one run and restores the spoiler guard after cancellation', async () => {
  const submit = vi.fn<Bridge['translate']>(async (_report, _options, _resume, _limits, preview) => {
    if (preview) throw Error('已取消本轮翻译')
    throw Error('未开启预览')
  })
  const { user, drop } = mount({ translate:submit })
  await drop()
  await user.click(screen.getByRole('switch', {name:'防剧透'}))
  await user.click(button('开始汉化'))
  expect(await screen.findByText(/已取消本轮翻译/)).toBeVisible()
  expect(screen.getByRole('switch', {name:'防剧透'})).toBeChecked()
})

it('passes the selected translation style from setup to the new fast task', async () => {
  const translate = vi.fn<Bridge['translate']>().mockResolvedValue({ ...paused, installed:true, done:48 })
  const { user, drop } = mount({ translate })
  await drop()
  await user.click(button('翻译配置'))
  await user.click(button('忠于原文'))
  await user.click(button('开始汉化'))
  await waitFor(() => expect(translate).toHaveBeenCalledWith(expect.any(Function), { ...fast, style:'忠于原文' }, false))
})

it('keeps term text out of the live expert glossary until the player reveals the run', async () => {
  const options = { ...expertOptions, terms:[suggestion] }
  const user = await openExpert({
    prepareExpert: async () => ({ ...project, options }),
    translate: async emit => {
      emit({ done:1, total:48, stage:'translating' })
      return new Promise(() => {})
    },
    setPreview: async () => {},
  })
  await user.click(button('批量翻译'))
  const tracking = within(await screen.findByRole('region', {name:'翻译跟踪'}))
  await user.click(tracking.getByRole('button', {name:'术语表'}))
  expect(tracking.queryByText(suggestion.source)).toBeNull()
  await user.click(tracking.getByRole('switch', {name:'防剧透'}))
  expect(await tracking.findByText(suggestion.target)).toBeVisible()
  await user.type(tracking.getByRole('searchbox'), 'missing-xyz')
  expect(tracking.queryByText(suggestion.source)).toBeNull()
  await user.click(tracking.getByRole('switch', {name:'防剧透'}))
  expect(tracking.queryByRole('searchbox')).toBeNull()
})
