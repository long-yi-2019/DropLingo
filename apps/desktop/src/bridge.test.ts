import { afterEach, expect, it, vi } from 'vitest'
import { Channel } from '@tauri-apps/api/core'
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks'
import { bridge, type Options, type Progress, type ScanProgress } from './bridge'

afterEach(clearMocks)

it('sends only the current mode to the local lookup repair command', async () => {
  const calls = vi.fn()
  mockIPC((cmd, payload) => { calls(cmd, payload); return { total: 4 } })
  expect(await bridge.repairLookups(null)).toEqual({ total: 4 })
  await bridge.repairLookups('quality')
  expect(calls.mock.calls).toEqual([
    ['repair_lookups', { mode: null }],
    ['repair_lookups', { mode: 'quality' }],
  ])
})

it('keeps offline forecast and explicitly limited trial IPC independent of ordinary translation', async () => {
  const options = { mode: 'quality', review: true } as Options
  const calibration = { batches: 5, tokens: 42000, requests: 10 }
  const calls = vi.fn()
  mockIPC((cmd, payload) => { calls(cmd, payload); return {} })
  await bridge.forecast(options, false, true)
  await bridge.translate(() => {}, options, false, calibration)
  await bridge.translate(() => {}, options, true)
  expect(calls.mock.calls).toEqual([
    ['forecast', { options, resume: false, includeAnalysis: true }],
    ['run_task', { options, resume: false, calibration, progress: expect.any(Channel) }],
    ['run_task', { options, resume: true, progress: expect.any(Channel) }],
  ])
  expect(calls.mock.calls[2][1]).not.toHaveProperty('calibration')
})

it('scopes refusal reports, corrections and publication to a single mode', async () => {
  const calls = vi.fn()
  mockIPC((cmd, payload) => { calls(cmd, payload); return {} })
  await bridge.refusedRows('quality', 20)
  await bridge.saveRefused('fast', 83, '也许吧。')
  await bridge.retryRepair('quality', 19)
  await bridge.publishRepairs('fast')
  expect(calls.mock.calls).toEqual([
    ['refused_rows', { mode: 'quality', offset: 20 }],
    ['save_refused', { mode: 'fast', id: 83, target: '也许吧。' }],
    ['retry_repair', { mode: 'quality', id: 19 }],
    ['publish_repairs', { mode: 'fast' }],
  ])
})

it('pins installation to the reviewed package and keeps export formats and consent separate', async () => {
  const calls = vi.fn()
  const path = 'D:/夜行.dlpatch'
  const options = { format: 'zip' as const, author: '', patchVersion: '1.0', terms: [] }
  mockIPC((cmd, payload) => { calls(cmd, payload); return false })
  await bridge.inspectPackage(path)
  await bridge.previewPackage(path)
  await bridge.installPackage(path, 'reviewed-digest', true)
  expect(await bridge.exportPackage(options)).toBe(false)
  await bridge.patchState()
  await bridge.restorePatch('backup-a')
  await bridge.deleteBackup('backup-b')
  await bridge.completePatch()
  await bridge.launchGame()
  expect(calls.mock.calls).toEqual([
    ['inspect_package', { path }],
    ['preview_package', { path }],
    ['install_package', { path, digest: 'reviewed-digest', partial: true }],
    ['export_package', { options }],
    ['patch_state', {}],
    ['restore_patch', { id: 'backup-a' }],
    ['delete_backup', { id: 'backup-b' }],
    ['complete_patch', {}],
    ['launch_game', {}],
  ])
})

it('sends the same four independent font settings to the local check and apply commands', async () => {
  const calls = vi.fn()
  const path = 'D:/字体/夕颜.ttc'
  const settings = {
    dialogue: { font: 'bundled', scale: 85 }, name: { font: path, scale: 105 },
    choice: { font: 'auto', scale: 100 }, interface: { font: 'original', scale: 95 },
  }
  mockIPC((cmd, payload) => { calls(cmd, payload); return [] })
  await bridge.fontState()
  await bridge.inspectFont(path)
  await bridge.previewFont(path)
  await bridge.checkFonts(settings)
  await bridge.applyFonts(settings)
  expect(calls.mock.calls).toEqual([
    ['font_state', {}], ['inspect_font', { path }], ['preview_font', { font: path }],
    ['check_fonts', { settings }], ['apply_fonts', { settings }],
  ])
})

it('scopes translation memory discovery, comparison and history removal to the selected mode and source', async () => {
  const calls = vi.fn()
  mockIPC((cmd, payload) => { calls(cmd, payload); return [] })
  await bridge.memorySources('expert')
  await bridge.memoryPreview('expert', 'old-project')
  await bridge.forgetMemory('expert', 'old-history')
  expect(calls.mock.calls).toEqual([
    ['memory_sources', { mode: 'expert' }],
    ['memory_preview', { mode: 'expert', id: 'old-project' }],
    ['forget_memory', { mode: 'expert', id: 'old-history' }],
  ])
})

it('tries the analysis cache by default and bypasses it only for explicit reanalysis', async () => {
  const calls = vi.fn()
  mockIPC((cmd, payload) => { calls(cmd, payload); return { terms: [], world: '', cached: true } })
  expect((await bridge.analyze()).cached).toBe(true)
  await bridge.analyze(true)
  expect(calls.mock.calls).toEqual([['analyze', { force: false }], ['analyze', { force: true }]])
})

it('deletes only the analysis cache and returns the native deletion flag', async () => {
  const calls = vi.fn()
  mockIPC((cmd, payload) => { calls(cmd, payload); return false })
  expect(await bridge.clearAnalysis()).toBe(false)
  expect(calls.mock.calls).toEqual([['clear_analysis', {}]])
})

it('submits all options and a progress channel to run_task without dropping review updates', async () => {
  const options: Options = {
    mode: 'quality', style: '自然流畅', world: '', terms: [], prompt: '',
    memory: true, memoryNotes: [], warmup: true, reuse: true,
    sharedUi: true, references: false, memorySource: '', compactContext: true, semanticReview: true,
    budget: 4096, batchSize: 24, concurrency: 1, review: true, polish: false, rules: [], examples: true,
  }
  const task = { options, done: 4, total: 4, flagged: 0, installed: true, compatible: true, sourceMatches: true,
    promptVersion: '0.4.1', promptMatches: true }
  const update = { stage: 'review', done: 4, total: 4 } as const
  const onProgress = vi.fn()
  mockIPC((cmd, payload) => {
    expect(cmd).toBe('run_task')
    expect(payload).toEqual({ options, resume: true, progress: expect.any(Channel) })
    const { progress } = payload as { progress: Channel<Progress> }
    progress.onmessage(update)
    return task
  })
  expect(await bridge.translate(onProgress, options, true)).toEqual(task)
  expect(onProgress).toHaveBeenCalledWith(update)
})

it('passes the ordered replacement rules to the native save dialog', async () => {
  const rules = [{ stage: 'pre' as const, from: 'Sir', to: '先生', enabled: true, sourceContains: 'Sir ', speaker: 'a' }]
  mockIPC((cmd, payload) => {
    expect(cmd).toBe('export_rules')
    expect(payload).toEqual({ rules })
    return true
  })
  expect(await bridge.exportRules(rules)).toBe(true)
})

it('connects a native scan channel to the caller without dropping its first progress event', async () => {
  const onProgress = vi.fn()
  const path = 'D:/游戏/Hello.exe'
  const update = { stage: 'archives', done: 1, total: 3 } as const
  const game = { name: 'Hello', path, count: 2, installed: false, archives: 3, compiled: 2, warnings: [] }
  mockIPC((cmd, payload) => {
    expect(cmd).toBe('scan')
    expect(payload).toEqual({ path, progress: expect.any(Channel) })
    const { progress } = payload as { progress: Channel<ScanProgress> }
    progress.onmessage(update)
    return game
  })
  expect(await bridge.scan(path, onProgress)).toEqual(game)
  expect(onProgress).toHaveBeenCalledWith(update)
})

it('v06 keeps usage and memory reads separate from requests and clearing the ledger', async () => {
  const calls = vi.fn()
  mockIPC((cmd, payload) => { calls(cmd, payload); return {} })
  await bridge.getUsage()
  await bridge.memories(30, 30)
  const expected = {
    requests: 7, input: 3051, output: 771, cached: 1024, reportedInput: 2050, unknown: 1,
    retries: 1, throttled: 1, elapsedMs: 20100, cost: .012, saved: .002, reservedTokens: 250,
    reservedCost: .001, pending: 0, blocked: false, unpriced: 0, unreserved: 1,
  }
  await bridge.resetUsage(expected)
  expect(calls.mock.calls.map(([cmd]) => cmd)).toEqual(['get_usage', 'memories', 'reset_usage'])
  expect(calls.mock.calls[1][1]).toEqual({ offset: 30, limit: 30 })
  expect(calls.mock.calls[2][1]).toEqual({ expected })
})

it('enables the preview channel only for opted-in runs and keeps it out of saved translation options', async () => {
  const calls = vi.fn()
  mockIPC((cmd, payload) => { calls(cmd, payload); return {} })
  const options = { mode:'expert' } as Options
  await bridge.translate(() => {}, options, true, undefined, true)
  expect(calls).toHaveBeenCalledWith('run_task', { options, resume:true, preview:true, progress:expect.any(Channel) })
  await bridge.setPreview(false)
  expect(calls).toHaveBeenLastCalledWith('set_preview', {enabled:false})
})
