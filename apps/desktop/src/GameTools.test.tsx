import { act, fireEvent, render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { expect, it, vi } from 'vitest'
import { bridge, type Bridge, type Game, type NativeChinese, type Task } from './bridge'
import App from './App'
import { initialOptions } from './Modes'

const estimate = { requests: 8, tokens: 2300000, input: 2000000, output: 300000, seconds: 7200, problem: '' }
const estimates = { fast: estimate, quality: { ...estimate, requests: 17 }, expert: { ...estimate, requests: 10 } }
const game: Game = {
  name: 'NightTrain', path: 'D:\\游戏\\NightTrain', count: 48, installed: false, warnings: [],
  compatibility: {
    level: 'ok', engine: '8.6.2', version: '1.2', title: '夜行列车', canLaunch: true,
    occurrences: 64, unique: 48, excluded: [], estimates,
    checks: [
      { level: 'ok', label: '游戏结构', detail: '12 个源脚本' },
      { level: 'warning', label: '已有汉化', detail: '发现语言目录，请在原始语言下使用。' },
    ],
  },
}
const installed = { ...game, installed: true }
const warning: Game = { ...game, compatibility: {
  ...game.compatibility!, level: 'warning', unique: 50, excluded: ['Outside', 'Inside'],
  checks: [...game.compatibility!.checks, { level: 'warning', label: '默认语言表', detail: '已排除 2 个冲突键' }],
} }
const configured = async () => ({ configured: true, hasKey: true, rememberKey: false, baseUrl: 'mock', model: 'mock',
  policy: { inputPrice: 1, outputPrice: 4, cachedPrice: .01, costLimit: 0, tokenLimit: 0 } })
const metadata = { gameName: '夜行列车', gameVersion: '1.1', author: '甲', patchVersion: '2.2' }
const path = 'D:/夜行列车.DLPATCH'
const partial = { metadata, status: 'partial' as const, matched: 43, total: 48, translations: 46, terms: 17, digest: 'reviewed' }
const expert: Task = {
  options: initialOptions('expert'), done: 43, total: 48, flagged: 0, installed: false, compatible: true,
  sourceMatches: true, promptMatches: true, promptVersion: '0.8',
}
const backups = [
  { id: 'recent', created: 1700000500, compatible: true, count: 43 },
  { id: 'older', created: 1700000000, compatible: false, count: 11 },
]
const patch = { count: 43, canComplete: true, canExport: false, canRestore: true, backups }
const button = (name: string | RegExp) => screen.getByRole('button', { name })
const settings = {
  dialogue: { font: 'auto', scale: 90 }, name: { font: 'bundled', scale: 115 },
  choice: { font: 'auto', scale: 95 }, interface: { font: 'original', scale: 100 },
}
const fonts = [
  { font: 'bundled', name: '内置黑体', source: 'bundled', chinese: true },
  { font: 'original', name: '游戏原字体', source: 'original', chinese: false },
  { font: 'D:/font.ttf', name: '宋体', source: 'system', chinese: true },
  { font: 'D:/other.ttf', name: '黑体', source: 'system', chinese: true },
]
const local = { font: 'D:/Chinese.ttc', name: '楷体', source: 'custom', chinese: true }

function mount(changes: Partial<Bridge> = {}) {
  let onDrop!: (path: string) => void
  const translate = vi.fn()
  const analyze = vi.fn()
  const api: Bridge = {
    ...bridge,
    getSettings: async () => ({ configured: false, hasKey: false, rememberKey: false, baseUrl: '', model: '' }),
    onDrop: async listen => { onDrop = listen; return () => {} },
    scan: async () => game,
    chooseGame: async () => game.path,
    choosePatch: async () => path,
    inspectPackage: async () => metadata,
    previewPackage: async () => partial,
    patchState: async () => patch,
    fontState: async () => ({ settings, fonts }),
    memorySources: async () => [],
    rows: async () => ({ total: 0, rows: [] }),
    scenes: async () => [],
    translate, analyze,
    ...changes,
  }
  render(<App api={api} />)
  return { user: userEvent.setup(), drop: (src = game.path) => act(async () => onDrop(src)), translate, analyze }
}

const chinese: NativeChinese = {
  status: 'likely', language: 'schinese', storyTotal: 1200, storyMatched: 1199, storyTranslated: 1193,
  stringsMatched: 16, stringsTranslated: 13, empty: 1, unchanged: 2, hasSwitch: true, hasFont: true, limited: false,
}
function localized(changes: Partial<NativeChinese> = {}, canLaunch = true): Game {
  return { ...warning, compatibility: {
    ...warning.compatibility!, canLaunch, nativeChinese: { ...chinese, ...changes },
  } }
}

it('prioritizes playing the existing Chinese translation until an explicit choice, distinct from model consent', async () => {
  const launchGame = vi.fn().mockResolvedValue(undefined)
  const { user, drop, analyze, translate } = mount({ getSettings: configured, scan: async () => localized(), launchGame })
  await drop()
  expect(screen.getByText('检测到较完整的中文翻译')).toBeVisible()
  expect(screen.getByText('DropLingo 补丁').parentElement).toHaveTextContent('未安装')
  expect(screen.queryByText('尚未汉化')).toBeNull()
  expect(screen.queryByRole('button', { name: '开始汉化' })).toBeNull()
  expect(screen.queryByRole('region', { name: '整作估算' })).toBeNull()
  expect(launchGame).not.toHaveBeenCalled()
  await user.click(button('启动游戏'))
  expect(launchGame).toHaveBeenCalledTimes(1)
  expect(await screen.findByText(/已启动游戏/)).toBeVisible()
  await user.click(button('查看详情'))
  const evidence = screen.getByRole('region', { name: '中文识别依据' })
  expect(evidence).toHaveTextContent(/schinese/)
  expect(evidence).toHaveTextContent(/1,199 \/ 1,200/)
  expect(evidence).toHaveTextContent(/含汉字.*1,193/)
  expect(evidence).toHaveTextContent(/16.*13/)
  expect(evidence).toHaveTextContent(/空译文.*1.*原译相同.*2/)
  expect(evidence).toHaveTextContent(/语言切换入口.*字体/)
  await user.click(button('关闭'))
  await user.click(button('仍要翻译'))
  await user.click(button('质量'))
  await user.click(button('AI 分析游戏'))
  const consent = screen.getByRole('dialog', { name: '确认预检提示' })
  expect(consent).toHaveTextContent('检测到较完整的中文翻译')
  expect(consent).toHaveTextContent('已排除 2 个冲突键')
  await user.click(button('取消'))
  expect(analyze).not.toHaveBeenCalled()
  expect(translate).not.toHaveBeenCalled()
  await drop()
  expect(button('仍要翻译')).toBeVisible()
})

it('offers the folder for a directory scan without API access, keeping offline patch installation available', async () => {
  const openFolder = vi.fn().mockResolvedValue(undefined)
  const { user, drop } = mount({ scan: async () => localized({}, false), openFolder })
  await drop()
  expect(screen.queryByRole('button', { name: '启动游戏' })).toBeNull()
  await user.click(button('打开游戏目录'))
  expect(openFolder).toHaveBeenCalledTimes(1)
  await user.click(button('补丁管理'))
  expect(await screen.findByRole('button', { name: '导入补丁' })).toBeEnabled()
})

it.each([
  ['partial', '检测到部分中文翻译'],
  ['unknown', '发现中文资源，完整性未知'],
] as const)('shows %s before translation and avoids claiming coverage without a story denominator', async (status, label) => {
  const { user, drop, translate } = mount({ getSettings: configured, scan: async () => localized({
    status, storyTotal: 0, storyMatched: 0, storyTranslated: 0, limited: true, hasSwitch: false, hasFont: false,
  }) })
  await drop()
  expect(screen.getByText(label)).toBeVisible()
  await user.click(button('兼容性详情'))
  const evidence = screen.getByRole('region', { name: '中文识别依据' })
  expect(evidence).toHaveTextContent(/无法.*剧情/)
  expect(evidence).toHaveTextContent('上限')
  expect(evidence).not.toHaveTextContent(/0 \/ 0|%/)
  await user.click(button('关闭'))
  await user.click(button('开始汉化'))
  expect(screen.getByRole('dialog')).toHaveTextContent(label)
  await user.click(button('取消'))
  expect(translate).not.toHaveBeenCalled()
})

it('keeps native translations separate from installed patches and resumable tasks', async () => {
  const scan = vi.fn().mockResolvedValueOnce({ ...localized(), installed: true })
    .mockResolvedValueOnce({ ...localized(), tasks: [{ ...expert, options: initialOptions('fast') }] })
    .mockResolvedValueOnce({ ...game, compatibility: { ...game.compatibility, nativeChinese: { ...chinese, status: 'none' } } })
  const { user, drop } = mount({ getSettings: configured, scan })
  await drop()
  expect(screen.getByText('DropLingo 补丁').parentElement).toHaveTextContent('已安装')
  expect(screen.getByText('检测到较完整的中文翻译')).toBeVisible()
  expect(button('卸载汉化')).toBeEnabled()
  await user.click(button('重新汉化'))
  expect(screen.getByRole('dialog')).toHaveTextContent('检测到较完整的中文翻译')
  await user.click(button('取消'))
  await drop()
  expect(button('继续汉化')).toBeEnabled()
  await drop()
  expect(screen.getByText('未发现中文翻译')).toBeVisible()
  expect(button('开始汉化')).toBeEnabled()
})

it('refreshes compatibility with the latest offline lookup report on an imported patch', async () => {
  const translationState = {
    sites: 4, lookup: 3, raw: 1, mixed: 0, unknown: 0, checked: true,
    covered: 3, ineffective: 1, missing: 0, unverified: 0, repairable: 1, repaired: 0, examples: [],
  }
  const checks = {
    total: 48, missingKeys: 0, supplemental: 0, uncertain: 0, fallbacks: 0, uncheckedFonts: 0,
    note: '', playback: null, unmatched: 0, ticket: '', repairable: 0, translationState,
  }
  const repairLookups = vi.fn().mockResolvedValue({
    ...checks, translationState: { ...translationState, repairable: 0, repaired: 1, ineffective: 0, covered: 4 },
  })
  const { user, drop } = mount({
    scan: async () => ({ ...installed, compatibility: { ...installed.compatibility!, translationState } }),
    inspectIntegrity: vi.fn().mockResolvedValueOnce(checks).mockRejectedValueOnce(new Error('补丁已更换。')), repairLookups,
  })
  await drop()
  await user.click(button('完整性检查'))
  await user.click(button('开始检查'))
  await user.click(button('自动修复并复测'))
  await user.click(button('确认修复 1 处'))
  expect(repairLookups).toHaveBeenCalledWith(null)
  await user.click(button('关闭'))
  await user.click(button('兼容性详情'))
  const report = screen.getByRole('region', { name: '翻译状态分析' })
  expect(report).toHaveTextContent('已匹配译文 4')
  expect(report).toHaveTextContent('已修复 1 处')
  expect(report).not.toHaveTextContent('可自动修复 1 处')
  await user.click(button('关闭'))
  await user.click(button(/完整性检查/))
  await user.click(button('重新检查'))
  expect(await screen.findByRole('alert')).toHaveTextContent('补丁已更换。')
  await user.click(button('关闭'))
  await user.click(button('兼容性详情'))
  expect(screen.getByRole('dialog')).not.toHaveTextContent(/可自动修复|已修复/)
})

it('summarizes the automatic checks, hides conflict text until requested and estimates the selected default mode without discounts', async () => {
  const { user, drop, analyze, translate } = mount({ scan: async () => warning, getSettings: configured })
  await drop()
  expect(button('兼容性详情')).toHaveTextContent('预检有提示')
  const estimate = screen.getByRole('region', { name: '整作估算' })
  expect(estimate).toHaveTextContent(/默认.*8 次请求.*2,300,000 Token.*2 小时.*¥3.20/)
  await user.click(button('质量'))
  expect(estimate).toHaveTextContent('17 次请求')
  await user.click(button('兼容性详情'))
  const report = screen.getByRole('dialog')
  expect(report).toHaveTextContent(/64 处.*50 条.*48 条/)
  expect(report).toHaveTextContent(/不计缓存折扣/)
  expect(within(report).queryByText('Outside')).toBeNull()
  await user.click(within(report).getByText(/查看.*冲突键/))
  expect(within(report).getByText('Outside')).toBeVisible()
  expect(within(report).getByText('Inside')).toBeVisible()
  expect(analyze).not.toHaveBeenCalled()
  expect(translate).not.toHaveBeenCalled()
})

it('distinguishes a passed check with unknown pricing from a free request', async () => {
  const { drop } = mount()
  await drop()
  expect(button('兼容性详情')).toHaveTextContent('预检通过')
  const estimate = screen.getByRole('region', { name: '整作估算' })
  expect(estimate).toHaveTextContent('未设置单价')
  expect(estimate).not.toHaveTextContent('¥0')
})

it('asks before analysis or translation, keeps consent for this scan only and never calls on cancellation', async () => {
  const { drop, user, analyze, translate } = mount({ scan: async () => warning, getSettings: configured })
  analyze.mockResolvedValue({ world: '', terms: [] })
  translate.mockResolvedValue({ ...expert, installed: true, done: 48, options: initialOptions('quality') })
  await drop()
  await user.click(button('开始汉化'))
  expect(screen.getByRole('dialog', { name: '确认预检提示' })).toHaveTextContent('已排除 2 个冲突键')
  await user.click(button('取消'))
  expect(translate).not.toHaveBeenCalled()
  await user.click(button('质量'))
  await user.click(button('AI 分析游戏'))
  expect(analyze).not.toHaveBeenCalled()
  await user.click(button('继续'))
  expect(analyze).toHaveBeenCalledTimes(1)
  await user.click(button('开始汉化'))
  expect(translate).toHaveBeenCalledTimes(1)
  await drop()
  await user.click(button('开始汉化'))
  expect(screen.getByRole('dialog', { name: '确认预检提示' })).toBeVisible()
  expect(translate).toHaveBeenCalledTimes(1)
})

it('includes warnings in the existing replacement confirmation without a second prompt', async () => {
  const { drop, user, translate } = mount({ scan: async () => ({ ...warning, installed: true }), getSettings: configured })
  translate.mockResolvedValue({ ...expert, installed: true, done: 48, options: initialOptions('fast') })
  await drop()
  await user.click(button('重新汉化'))
  expect(screen.getByRole('dialog', { name: '重新汉化游戏？' })).toHaveTextContent('已排除 2 个冲突键')
  expect(translate).not.toHaveBeenCalled()
  await user.click(button('确认重新汉化'))
  expect(translate).toHaveBeenCalledTimes(1)
})

it('allows offline expert setup while guarding selected rows, batch translation and analysis', async () => {
  const retranslate = vi.fn()
  const { drop, user, translate, analyze } = mount({
    scan: async () => warning, getSettings: configured, retranslate,
    prepareExpert: async () => ({ ...expert, done: 0 }),
    rows: async () => ({ total: 1, rows: [{ id: 0, source: 'Hello', target: '', originalTarget: '', speaker: '', scene: '', locked: false, ambiguous: false, issue: '' }] }),
    context: async () => [],
  })
  await drop()
  await user.click(button('专家'))
  await user.click(button('进入专家工作区'))
  await user.click(await screen.findByLabelText('选择第 1 条'))
  await user.click(button(/重译选中/))
  expect(screen.getByRole('dialog', { name: '确认预检提示' })).toBeVisible()
  await user.click(button('取消'))
  expect(retranslate).not.toHaveBeenCalled()
  await user.click(button('批量翻译'))
  expect(screen.getByRole('dialog', { name: '确认预检提示' })).toBeVisible()
  await user.click(button('取消'))
  expect(translate).not.toHaveBeenCalled()
  await user.click(button('术语与角色'))
  await user.click(button('AI 分析游戏'))
  expect(screen.getByRole('dialog', { name: '确认预检提示' })).toBeVisible()
  expect(analyze).not.toHaveBeenCalled()
})

it('blocks overlong batches by mode, but lets experts increase the saved context budget before retrying', async () => {
  const invalid = { ...estimate, problem: '单条文本超出预算' }
  const { drop, user, translate } = mount({
    scan: async () => ({ ...game, compatibility: { ...game.compatibility!, estimates: { ...estimates, fast: invalid, expert: invalid } } }),
    getSettings: configured, prepareExpert: async () => ({ ...expert, done: 0 }),
    saveOptions: async options => ({ ...expert, done: 0, options }),
  })
  await drop()
  expect(screen.getByText(/单条文本超出预算/)).toBeVisible()
  expect(button('开始汉化')).toBeDisabled()
  await user.click(button('质量'))
  expect(button('AI 分析游戏')).toBeEnabled()
  await user.click(button('专家'))
  await user.click(button('进入专家工作区'))
  expect(button('批量翻译')).toBeDisabled()
  await user.click(button('翻译配置'))
  expect(button('AI 分析游戏')).toBeDisabled()
  fireEvent.change(screen.getByLabelText('上下文预算'), { target: { value: '8192' } })
  await user.click(button('保存配置'))
  await user.click(button('译文'))
  expect(button('批量翻译')).toBeEnabled()
  expect(translate).not.toHaveBeenCalled()
})

it('prevents expert analysis when the shared quality analysis fails its own budget check', async () => {
  const quality = { ...estimate, problem: '质量模式预算不足' }
  const { drop, user, analyze } = mount({
    scan: async () => ({ ...game, compatibility: { ...game.compatibility!, estimates: { ...estimates, quality } } }),
    getSettings: configured, prepareExpert: async () => ({ ...expert, done: 0 }),
  })
  await drop()
  await user.click(button('专家'))
  await user.click(button('进入专家工作区'))
  expect(button('批量翻译')).toBeEnabled()
  await user.click(button('术语与角色'))
  expect(button('AI 分析游戏')).toBeDisabled()
  expect(screen.getByText(/质量模式预算不足/)).toBeVisible()
  expect(analyze).not.toHaveBeenCalled()
})

it('keeps an incoming package across game selection and binds partial consent to the matching report', async () => {
  const scan = vi.fn().mockResolvedValueOnce(game).mockResolvedValue(installed)
  const installPackage = vi.fn(async () => {})
  const { drop, user, translate, analyze } = mount({ scan, installPackage })
  await drop(path)
  expect(scan).not.toHaveBeenCalled()
  expect(screen.getByText(/夜行列车/)).toBeVisible()
  expect(screen.getByText(/夜行列车/)).toHaveTextContent('甲')
  await user.click(button('选择文件夹'))
  const review = await screen.findByRole('dialog', { name: '安装补丁' })
  expect(review).toHaveTextContent(/1\.1/)
  expect(review).toHaveTextContent(/1\.2/)
  expect(review).toHaveTextContent(/43.*48/)
  expect(review).toHaveTextContent(/5 条/)
  expect(button('确认安装')).toBeDisabled()
  await user.click(screen.getByLabelText(/仅安装匹配/))
  await user.click(button('取消'))
  expect(installPackage).not.toHaveBeenCalled()
  await drop(path)
  expect(button('确认安装')).toBeDisabled()
  await user.click(screen.getByLabelText(/仅安装匹配/))
  await user.click(button('确认安装'))
  expect(installPackage).toHaveBeenCalledWith(path, partial.digest, true)
  expect(scan).toHaveBeenCalledTimes(2)
  expect(await screen.findByText(/已安装.*草稿/)).toBeVisible()
  expect(button('卸载汉化')).toBeEnabled()
  expect(translate).not.toHaveBeenCalled()
  expect(analyze).not.toHaveBeenCalled()
})

it('reviews exact matches offline and explains changed files without claiming success', async () => {
  const installPackage = vi.fn(async () => { throw new Error('补丁已变化，请重新导入。') })
  const { user, drop } = mount({
    previewPackage: async () => ({ ...partial, status: 'exact', matched: 48, translations: 48 }), installPackage,
  })
  await user.click(button('导入补丁'))
  await drop()
  expect(await screen.findByText(/完全匹配/)).toBeVisible()
  await user.click(button('确认安装'))
  expect(installPackage).toHaveBeenCalledWith(path, partial.digest, false)
  expect(await screen.findByRole('alert')).toHaveTextContent('重新导入')
  await user.click(button('取消'))
  expect(screen.queryByText('已安装补丁')).not.toBeInTheDocument()
  expect(button('配置 API')).toBeEnabled()
})

it('does not bind a rejected file or treat it as a game when waiting for a valid game', async () => {
  const scan = vi.fn(async () => game)
  const previewPackage = vi.fn()
  const { drop } = mount({ scan, previewPackage,
    inspectPackage: async () => { throw new Error('补丁 JSON 格式错误，请重新下载。') },
  })
  await drop(path)
  expect(scan).not.toHaveBeenCalled()
  expect(await screen.findByRole('alert')).toHaveTextContent('重新下载')
  expect(screen.getByRole('alert')).not.toHaveTextContent('模型')
  await drop()
  expect(previewPackage).not.toHaveBeenCalled()
})

it('explains how to use an independent ZIP instead of sending it to the game scanner', async () => {
  const scan = vi.fn(async () => { throw new Error('未找到 Ren’Py 游戏。') })
  const { drop } = mount({ scan })
  await drop('D:/独立汉化包.ZIP')
  expect(scan).not.toHaveBeenCalled()
  expect(screen.getByRole('alert')).toHaveTextContent(/解压.*\.dlpatch/)
})

it('distinguishes extra lines in an older package from missing translations in the local game', async () => {
  const { drop } = mount({
    previewPackage: async () => ({ ...partial, matched: 48, total: 48, translations: 51 }),
  })
  await drop()
  await drop(path)
  const report = await screen.findByRole('region', { name: '匹配报告' })
  expect(report).toHaveTextContent(/3 条.*不会安装/)
  expect(report).not.toHaveTextContent(/0 条.*补译/)
  expect(button('确认安装')).toBeDisabled()
})

it('helps the player find a previous expert draft when creating a second draft is unsafe', async () => {
  const { drop, user } = mount({
    scan: async () => ({ ...installed, tasks: [expert] }),
    patchState: async () => ({ ...patch, canComplete: false }),
  })
  await drop()
  await user.click(button('补丁管理'))
  expect(await screen.findByText(/已有专家草稿.*专家工作区/)).toBeVisible()
  expect(screen.queryByRole('button', { name: '补译缺失文本' })).not.toBeInTheDocument()
})

it('presents compatibility checks and keeps only safe actions available when writes are blocked', async () => {
  const blocked: Game = { ...installed, compatibility: { ...game.compatibility!, level: 'blocked', canLaunch: false,
    checks: [...game.compatibility!.checks, { level: 'blocked', label: '写入权限', detail: '请移到可写目录。' }] } }
  const { user, drop } = mount({ scan: async () => blocked,
    getSettings: async () => ({ configured: true, hasKey: true, rememberKey: false, baseUrl: 'mock', model: 'mock' }),
  })
  await drop()
  expect(button('兼容性详情')).toHaveTextContent('预检未通过')
  expect(button('重新汉化')).toBeDisabled()
  expect(button('卸载汉化')).toBeEnabled()
  await user.click(button('兼容性详情'))
  const info = screen.getByRole('dialog')
  for (const text of ['8.6.2', '1.2', '12 个源脚本', '已有汉化', '请移到可写目录']) expect(info).toHaveTextContent(text)
  await user.click(button('关闭'))
  await user.click(button('字体设置'))
  expect(await screen.findByRole('button', { name: '应用字体' })).toBeDisabled()
  await user.click(button('关闭'))
  await user.click(button('补丁管理'))
  expect(await screen.findByRole('button', { name: '启动游戏' })).toBeDisabled()
  expect(button('卸载汉化')).toBeEnabled()
  expect(button('恢复')).toBeDisabled()
  await user.click(button('关闭'))
  await drop(path)
  expect(button('确认安装')).toBeDisabled()
})

it('starts only an explicit launcher, requires consent to delete a backup, then re-scans after restoring', async () => {
  const launchGame = vi.fn(async () => {})
  const restorePatch = vi.fn(async () => {})
  const deleteBackup = vi.fn(async () => {})
  const scan = vi.fn(async () => installed)
  const patchState = vi.fn().mockResolvedValueOnce(patch).mockResolvedValue({ ...patch, backups: [backups[0]] })
  const { drop, user } = mount({ launchGame, restorePatch, deleteBackup, scan, patchState })
  const launcher = game.path + '\\NightTrain.exe'
  await drop(launcher)
  expect(launchGame).not.toHaveBeenCalled()
  await user.click(button('补丁管理'))
  await user.click(await screen.findByRole('button', { name: '启动游戏' }))
  expect(launchGame).toHaveBeenCalledOnce()
  const old = within(screen.getByText(/11 条/).closest('li')!)
  expect(old.queryByRole('button', { name: '恢复' })).not.toBeInTheDocument()
  await user.click(old.getByRole('button', { name: '删除备份' }))
  expect(deleteBackup).not.toHaveBeenCalled()
  await user.click(button('确认删除'))
  expect(deleteBackup).toHaveBeenCalledWith('older')
  expect(screen.queryByText(/11 条/)).not.toBeInTheDocument()
  await user.click(await screen.findByRole('button', { name: '恢复' }))
  expect(restorePatch).not.toHaveBeenCalled()
  await user.click(button('确认恢复'))
  expect(restorePatch).toHaveBeenCalledWith('recent')
  expect(scan).toHaveBeenLastCalledWith(launcher, expect.any(Function))
  expect(await screen.findByText(/已恢复/)).toBeVisible()
})

it('warns before removing a same-size patch from an incompatible version', async () => {
  const uninstall = vi.fn()
  const { user, drop } = mount({ uninstall, scan: async () => installed,
    patchState: async () => ({ ...patch, count: 48, canComplete: false, canExport: false, canRestore: false }) })
  await drop()
  await user.click(button('补丁管理'))
  await screen.findByText(/已安装 48 条译文/)
  expect(button('导出补丁')).toBeDisabled()
  expect(screen.getByText(/与当前游戏的文本或语境不匹配/)).toBeVisible()
  await user.click(within(screen.getByRole('dialog')).getByRole('button', { name: '卸载汉化' }))
  expect(await screen.findByText(/无法在当前版本直接恢复/)).toBeVisible()
  await user.click(button('取消'))
  expect(uninstall).not.toHaveBeenCalled()
})

it('explains uncertain restore eligibility when the backup record cannot be read', async () => {
  const { user, drop } = mount({ scan: async () => installed, patchState: async () => { throw Error('locked') } })
  await drop()
  await user.click(button('卸载汉化'))
  expect(await screen.findByText(/无法确认备份/)).toBeVisible()
  expect(button('确认卸载')).toBeEnabled()
})

it('shares only explicitly selected terms, never sends them to the independent ZIP', async () => {
  const exportPackage = vi.fn(async () => true)
  const terms = [{ source: 'A', target: '甲', alternatives: [], note: '隐私', kind: 'character' as const }]
  const task = { ...expert, options: { ...initialOptions('fast'), terms } }
  const { user, drop } = mount({ exportPackage, scan: async () => ({ ...installed, tasks: [task] }),
    patchState: async () => ({ ...patch, count: 48, canComplete: false, canExport: true }) })
  await drop()
  await user.click(button('补丁管理'))
  await user.click(await screen.findByRole('button', { name: '导出补丁' }))
  await user.type(screen.getByLabelText('作者'), '小明')
  expect(screen.getByLabelText(/附带.*术语/)).not.toBeChecked()
  await user.click(screen.getByLabelText(/附带.*术语/))
  await user.click(button('保存到本机'))
  expect(exportPackage).toHaveBeenCalledWith({ author: '小明', patchVersion: '1.0', format: 'dlpatch', terms })
  await user.click(button('导出补丁'))
  await user.click(screen.getByLabelText(/独立 ZIP/))
  await user.click(button('保存到本机'))
  expect(exportPackage).toHaveBeenLastCalledWith(expect.objectContaining({ format: 'zip', terms: [] }))
})

it('opens a local expert draft for the remaining text and leaves the model idle', async () => {
  const completePatch = vi.fn(async () => expert)
  const { user, drop, analyze, translate } = mount({ scan: async () => installed, completePatch })
  await drop()
  await user.click(button('补丁管理'))
  expect(await screen.findByText(/锁定已导入的译文/)).toBeVisible()
  await user.click(await screen.findByRole('button', { name: '补译缺失文本' }))
  expect(completePatch).toHaveBeenCalledOnce()
  expect(await screen.findByRole('heading', { name: '专家工作区' })).toBeVisible()
  expect(translate).not.toHaveBeenCalled()
  expect(analyze).not.toHaveBeenCalled()
})

it('filters fonts, applies a local collection to one category and previews its size before saving', async () => {
  const checkFonts = vi.fn(async () => [{ font: local.font, missing: '枫', count: 1, recommended: 'bundled' }])
  const applyFonts = vi.fn(async () => {})
  const inspectFont = vi.fn(async () => local)
  const { drop, user, translate } = mount({
    scan: async () => installed, chooseFont: async () => local.font, inspectFont, applyFonts, checkFonts,
  })
  await drop()
  await user.click(button('字体设置'))
  const search = await screen.findByLabelText('搜索字体')
  await user.type(search, '宋')
  const dialogue = screen.getByLabelText('对白字体')
  expect(within(dialogue).getByRole('option', { name: /宋体/ })).toBeVisible()
  expect(within(dialogue).queryByRole('option', { name: /^黑体/ })).not.toBeInTheDocument()
  await user.click(button('导入字体'))
  expect(inspectFont).toHaveBeenCalledWith(local.font)
  await user.selectOptions(dialogue, local.font)
  const preview = screen.getByRole('region', { name: '字体预览' })
  const text = within(preview).getByText(/列车/)
  const oldSize = text.style.fontSize
  fireEvent.change(screen.getByLabelText('对白字号比例'), { target: { value: '130' } })
  expect(text.style.fontSize).not.toBe(oldSize)
  const expected = { ...settings, dialogue: { font: local.font, scale: 130 } }
  await user.click(button('检查缺字'))
  expect(checkFonts).toHaveBeenCalledWith(expected)
  expect(await screen.findByText(/枫/)).toBeVisible()
  expect(applyFonts).not.toHaveBeenCalled()
  await user.click(button('自动推荐'))
  expect(screen.queryByText(/枫/)).not.toBeInTheDocument()
  expect(dialogue).toHaveValue('auto')
  await user.selectOptions(dialogue, local.font)
  await user.click(button('应用字体'))
  expect(applyFonts).toHaveBeenCalledWith(expect.objectContaining({ dialogue: expected.dialogue }))
  expect(translate).not.toHaveBeenCalled()
})

it('labels glyph checks before installation as samples and never recommends the font that is missing glyphs', async () => {
  const { drop, user } = mount({
    checkFonts: async () => [{ font: 'bundled', count: 1, missing: '𠮷', recommended: 'bundled' }],
  })
  await drop()
  await user.click(button('字体设置'))
  await user.click(await screen.findByRole('button', { name: '检查缺字' }))
  const dialog = screen.getByRole('dialog')
  expect(dialog).toHaveTextContent(/示例文字/)
  expect(dialog).toHaveTextContent(/𠮷/)
  expect(dialog).not.toHaveTextContent(/建议改用内置黑体/)
})

it('keeps font choices and reports read failures without pointing to unrelated model settings', async () => {
  const applyFonts = vi.fn(async () => { throw new Error('游戏已启动，请退出游戏后重试。') })
  const { user, drop } = mount({ applyFonts })
  await drop()
  await user.click(button('字体设置'))
  await user.selectOptions(await screen.findByLabelText('姓名字体'), 'original')
  await user.click(button('应用字体'))
  expect(applyFonts).toHaveBeenCalledWith({ ...settings, name: { font: 'original', scale: 115 } })
  expect(await screen.findByRole('alert')).toHaveTextContent(/退出游戏/)
  expect(screen.getByLabelText('姓名字体')).toHaveValue('original')
})

it('checks the final UI strings and confirms a local repair without model credentials', async () => {
  const display = { covered: 8, missing: 3, reused: 1, dictionary: 1, conflicts: 1, pending: 0, unchanged: 0,
    ticket: 'checked', rows: [
      { source: 'START', target: '开始冒险', kind: 'reuse', file: 'ui.rpy', line: 6 },
      { source: 'SAVE', target: '存档', kind: 'dictionary', file: 'ui.rpy', line: 7 },
      { source: 'LARGE', target: '', kind: 'conflict', file: 'ui.rpy', line: 8 },
    ] }
  const checks = { total: 48, missingKeys: 3, supplemental: 0, uncertain: 0, fallbacks: 0, uncheckedFonts: 0,
    note: '', playback: null, unmatched: 0, ticket: '', repairable: 0, display }
  const repairDisplays = vi.fn().mockResolvedValue({ ...checks, missingKeys: 0,
    display: { ...display, ticket: '', covered: 11, missing: 0, rows: [], reused: 0, dictionary: 0, conflicts: 0 } })
  const { user, drop } = mount({ scan: async () => installed, inspectIntegrity: vi.fn().mockResolvedValue(checks), repairDisplays })
  await drop()
  await user.click(button('完整性检查'))
  await user.click(button('开始检查'))
  const area = await screen.findByRole('region', { name: '界面文字覆盖' })
  expect(area).toHaveTextContent(/已覆盖 8.*缺少 3/)
  expect(area).toHaveTextContent('LARGE')
  await user.type(screen.getByRole('textbox', { name: '补译 LARGE' }), '大')
  await user.click(button('补全界面文字'))
  expect(repairDisplays).not.toHaveBeenCalled()
  await user.click(button('确认补全 3 条'))
  expect(repairDisplays).toHaveBeenCalledWith(null, 'checked', { LARGE: '大' }, 0)
  expect(await screen.findByText(/已覆盖 11.*缺少 0/)).toBeVisible()
})

const uiCoverage = (page = 0, ticket = 'v1') => ({ covered: 5, missing: 257, unchanged: 1, page,
  reused: 0, dictionary: 1, pending: 256, conflicts: 0, ticket, rows: [
    { source: page ? 'Next' : 'Hint [count]', target: '', file: 'cards.rpy', line: page + 5, kind: 'pending' },
    ...(!page ? [{ source: 'START', target: '开始', file: 'cards.rpy', line: 6, kind: 'dictionary' }] : []),
  ] })
const uiReport = (ticket = 'v1') => ({ total: 263, missingKeys: 257, supplemental: 0, uncertain: 0,
  fallbacks: 0, uncheckedFonts: 0, note: '', playback: null, unmatched: 0, ticket: '', repairable: 0,
  display: uiCoverage(0, ticket) })

it('retains display drafts on validation failure and recheck, including explicit skips', async () => {
  const inspectIntegrity = vi.fn().mockResolvedValueOnce(uiReport()).mockResolvedValue(uiReport('v2'))
  const repairDisplays = vi.fn().mockRejectedValueOnce(new Error('请保留变量。')).mockResolvedValue(uiReport('v3'))
  const { user, drop } = mount({ scan: async () => installed, inspectIntegrity, repairDisplays })
  await drop()
  await user.click(button('完整性检查'))
  await user.click(button('开始检查'))
  const input = () => screen.getByRole('textbox', { name: '补译 Hint [count]' })
  await user.clear(screen.getByRole('textbox', { name: '补译 START' }))
  await user.type(input(), '提示')
  await user.click(button('补全界面文字'))
  await user.click(button('确认补全 1 条'))
  expect(await screen.findByRole('alert')).toHaveTextContent('请保留变量')
  expect(input()).toHaveValue('提示')
  fireEvent.change(input(), { target: { value: '提示 [count]' } })
  await user.click(button('补全界面文字'))
  await user.click(button('确认补全 1 条'))
  expect(inspectIntegrity).toHaveBeenCalledTimes(1)
  expect(repairDisplays).toHaveBeenLastCalledWith(null, 'v1', { 'Hint [count]': '提示 [count]', START: '' }, 0)
  fireEvent.change(input(), { target: { value: '新草稿' } })
  await user.click(button('重新检查'))
  expect(input()).toHaveValue('新草稿')
})

it('submits only the active page of final keys and retains other pages while browsing', async () => {
  const displayPage = vi.fn().mockImplementation(async (_ticket, page) => uiCoverage(page))
  const repairDisplays = vi.fn().mockResolvedValue(uiReport('v2'))
  const { user, drop } = mount({ scan: async () => installed, inspectIntegrity: vi.fn().mockResolvedValue(uiReport()),
    displayPage, repairDisplays })
  await drop()
  await user.click(button('完整性检查'))
  await user.click(button('开始检查'))
  const first = () => screen.getByRole('textbox', { name: '补译 Hint [count]' })
  await user.type(first(), '我的草稿')
  await user.click(button('下一页'))
  expect(displayPage).toHaveBeenCalledWith('v1', 1)
  expect(button('下一页')).toBeDisabled()
  await user.type(screen.getByRole('textbox', { name: '补译 Next' }), '下一步')
  await user.click(button('上一页'))
  expect(first()).toHaveValue('我的草稿')
  await user.click(button('下一页'))
  expect(screen.getByRole('textbox', { name: '补译 Next' })).toHaveValue('下一步')
  await user.click(button('补全界面文字'))
  expect(button('上一页')).toBeDisabled()
  await user.click(button('取消'))
  expect(repairDisplays).not.toHaveBeenCalled()
  await user.click(button('补全界面文字'))
  await user.click(button('确认补全 1 条'))
  expect(repairDisplays).toHaveBeenCalledWith(null, 'v1', { Next: '下一步' }, 1)
  expect(first()).toHaveValue('我的草稿')
})

it('asks before discarding unsaved display drafts when the sheet is closed', async () => {
  const { user, drop } = mount({ scan: async () => installed, inspectIntegrity: vi.fn().mockResolvedValue(uiReport()) })
  await drop()
  await user.click(button('完整性检查'))
  await user.click(button('开始检查'))
  const input = () => screen.getByRole('textbox', { name: '补译 Hint [count]' })
  await user.type(input(), '本页暂存')
  await user.click(button('关闭'))
  await user.click(button('继续编辑'))
  expect(input()).toHaveValue('本页暂存')
  await user.click(button('关闭'))
  await user.click(button('放弃草稿并关闭'))
  expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
})
