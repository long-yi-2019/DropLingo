import { test } from 'node:test'
import assert from 'node:assert/strict'
import { actions, changeEndpoint, describeError } from '../src/workflow.ts'

const game = { name: 'NightTrain', path: 'D:/NightTrain', installed: false, count: 48, warnings: [] }

test('an installed patch with no scannable source remains removable only', () => {
  const view = actions({ kind: 'ready', game: { ...game, installed: true, count: 0 } }, true)
  assert.equal(view.uninstall, true)
  assert.equal(view.main, '重新汉化')
  assert.equal(view.disabled, true)
})

test('the main action cannot bypass a missing provider or trigger network on import', () => {
  assert.equal(actions({ kind: 'empty' }, true).disabled, true)
  assert.equal(actions({ kind: 'ready', game }, false).main, '配置 API')
  assert.equal(actions({ kind: 'ready', game }, true).main, '开始汉化')
  assert.equal(actions({ kind: 'done', game: { ...game, installed: true } }, true).main, '打开游戏目录')
})

test('progress only permits cancellation after start and before publishing', () => {
  for (const [done, cancellable] of [[null, false], [0, true], [24, true], [48, false]] as const) {
    const view = actions({
      kind: 'translating', game,
      progress: done === null ? null : { done, total: 48 },
    }, true)
    assert.equal(view.cancel, cancellable)
    assert.equal(view.busy, true)
    assert.equal(view.uninstall, false)
  }
})

test('file checks before a request and after the final batch are still cancellable', () => {
  for (const done of [0, 48]) {
    const view = actions({kind: 'translating', game, progress: {done, total: 48, checking: true}}, true)
    assert.equal(view.cancel, true)
  }
})

test('editing an endpoint clears the entered key while preserving model choice', () => {
  const draft = { apiKey: 'temporary', rememberKey: true, baseUrl: 'https://a.example', model: 'small' }
  const changed = changeEndpoint(draft, 'https://b.example')
  assert.equal(changed.apiKey, '')
  assert.equal(changed.model, 'small')
  assert.equal(draft.apiKey, 'temporary')
})

test('gives different remedies for authentication, limits, invalid output and file conflicts', () => {
  assert.match(describeError(new Error('服务返回 HTTP 401')), /密钥/)
  assert.match(describeError(new Error('服务返回 HTTP 429')), /稍后/)
  assert.match(describeError(new Error('译文改变了变量')), /模型/)
  assert.match(describeError(new Error('无法确认文件归属')), /备份/)
})
