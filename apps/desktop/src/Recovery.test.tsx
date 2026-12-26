import { act, render, screen } from '@testing-library/react'
import { expect, it, vi } from 'vitest'
import type { Game, Progress } from './bridge'
import { ProgressPanel } from './Workspace'
import { actions } from './workflow'

const game: Game = { name: '夜行列车', count: 24, path: 'D:/game', warnings: [], installed: false }
const recovery = { repaired: 7, queued: 3, unresolved: 1, waitSeconds: 0 }
const progress: Progress = { done: 24, total: 24, stage: 'repairing', recovery, pipelineDone: 4, pipelineTotal: 7 }

it('shows counts and distinguishes the repair queue from installation after the last normal batch', () => {
  render(<ProgressPanel game={game} progress={progress} />)
  expect(screen.getByRole('heading')).toHaveTextContent('集中补译')
  expect(screen.getByText('本阶段 4 / 7')).toBeVisible()
  expect(screen.getByText('自动修复 7 条')).toBeVisible()
  expect(screen.getByText('待补译 3 条')).toBeVisible()
  expect(screen.getByText('保留原文 1 条')).toBeVisible()
  expect(screen.queryByText(/已校验 24/)).not.toBeInTheDocument()
  expect(actions({ kind: 'translating', game, progress }, true).cancel).toBe(true)
})

it('distinguishes an isolated retry during translation from the end-of-game repair queue', () => {
  render(<ProgressPanel game={game} progress={{ ...progress, done: 7, recovery: { ...recovery, queued: 0 } }} />)
  expect(screen.getByRole('heading')).toHaveTextContent('自动修复')
  expect(screen.getByText('已处理 7 / 24 条')).toBeVisible()
  expect(screen.queryByText(/集中补译/)).not.toBeInTheDocument()
  expect(screen.queryByText(/本阶段/)).not.toBeInTheDocument()
})

it('shows a local countdown during cooldown, waits for actual recovery and leaves pause enabled', () => {
  vi.useFakeTimers()
  try {
    const cooling = { ...progress, stage: 'cooldown' as const, recovery: { ...recovery, waitSeconds: 3 } }
    const { rerender } = render(<ProgressPanel game={game} progress={cooling} expert />)
    expect(screen.getByText(/3 秒后自动重试/)).toBeVisible()
    expect(actions({ kind: 'translating', game, progress: cooling }, true).cancel).toBe(true)
    act(() => vi.advanceTimersByTime(2000))
    expect(screen.getByText(/1 秒后自动重试/)).toBeVisible()
    act(() => vi.advanceTimersByTime(2000))
    expect(screen.getByText(/等待服务恢复/)).toBeVisible()
    rerender(<ProgressPanel game={game} progress={progress} expert />)
    expect(screen.queryByText(/等待服务恢复|秒后自动重试/)).not.toBeInTheDocument()
    expect(screen.getByRole('heading')).toHaveTextContent('集中补译')
  } finally { vi.useRealTimers() }
})
