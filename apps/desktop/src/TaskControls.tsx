import { useState } from 'react'
import { Pause, X } from 'lucide-react'
import type { Bridge, Progress } from './bridge'
import { Button } from './components/ui/button'

type Props = {
  api: Bridge
  progress?: Progress | null
  canStop: boolean
  onError: (error: unknown) => void
}

export function TaskControls({ api, progress, canStop, onError }: Props) {
  const [stopping, setStopping] = useState<'pause' | 'cancel'>()
  async function stop(action: 'pause' | 'cancel') {
    setStopping(action)
    try {
      await api[action]()
    } catch (error) {
      setStopping(undefined)
      onError(error)
    }
  }
  const translating = progress !== undefined
  const disabled = !!stopping || !canStop
  return (
    <div className="flex justify-center gap-3">
      <Button variant="outline" size="lg" className="grow" disabled={disabled} onClick={() => stop('cancel')}>
        <X />{stopping === 'cancel' ? '正在取消，请等待当前请求结束…' : '取消任务'}
      </Button>
      {translating && (
        <Button size="lg" className="grow" disabled={disabled} onClick={() => stop('pause')}>
          <Pause />{stopping === 'pause' ? '正在暂停…' : !progress ? '正在准备…' :
            progress.stage === 'publishing' ? '正在安装补丁…' : '暂停任务'}
        </Button>
      )}
    </div>
  )
}
