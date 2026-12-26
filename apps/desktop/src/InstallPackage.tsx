import { useEffect, useState } from 'react'
import { PackageCheck } from 'lucide-react'
import type { Bridge, Game, PackagePreview } from './bridge'
import { Button } from './components/ui/button'
import { Dialog } from './components/ui/dialog'
import { describeError } from './workflow'

type Props = {
  api: Bridge
  path: string
  game: Game
  dismiss: () => void
  installed: (message: string) => void
}

const outcomes = { exact: '完全匹配', version: '版本不同', partial: '部分匹配' }

export function InstallPackage({ api, path, game, dismiss, installed }: Props) {
  const [report, setReport] = useState<PackagePreview>()
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [consent, setConsent] = useState(false)
  const partial = report?.status === 'partial'
  const blocked = game.compatibility?.level === 'blocked'

  useEffect(() => {
    let active = true
    api.previewPackage(path).then(
      result => { if (active) setReport(result) },
      error => { if (active) setError(describeError(error, 'local')) },
    )
    return () => { active = false }
  }, [api, path])

  const allowed = !!report?.matched && !busy && !blocked && (!partial || consent)
  async function install() {
    if (!allowed || !report) return
    setBusy(true)
    try {
      await api.installPackage(path, report.digest, partial)
      const next = report.matched < report.total ? '请在补丁管理中查看补译选项。' : ''
      installed('已安装 ' + report.matched.toLocaleString() + ' 条译文，保留本机草稿。' + next)
    } catch (error) {
      setBusy(false)
      setConsent(false)
      setError(describeError(error, 'local'))
    }
  }

  const meta = report?.metadata
  return (
    <Dialog title="安装补丁" description="仅在本机核对和安装，无需 API。请先退出游戏。" locked={busy} onDismiss={dismiss} className="w-[470px]">
      {report && meta ? (
        <>
          <dl className="my-4 grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1.5 text-[13px] [&>dt]:text-muted-foreground">
            <dt>本机游戏</dt><dd>{game.compatibility?.title || game.name} · {game.compatibility?.version || '版本未知'}</dd>
            <dt>适用游戏</dt><dd>{meta.gameName} · {meta.gameVersion || '版本未知'}</dd>
            <dt>补丁版本</dt><dd>{meta.patchVersion} · {meta.author || '未署名'}</dd>
            <dt>补丁内容</dt><dd>{report.translations.toLocaleString()} 条译文 · {report.terms.toLocaleString()} 条术语</dd>
          </dl>
          <section aria-label="匹配报告" className="rounded-xl bg-background p-3">
            <div className="flex items-center justify-between gap-2">
              <h3 className="flex items-center gap-2 font-semibold">
                <PackageCheck className="size-4 text-primary" />{outcomes[report.status]}
              </h3>
              <strong>{report.matched.toLocaleString()} / {report.total.toLocaleString()} 条</strong>
            </div>
            <div className="my-2 h-1.5 overflow-hidden rounded-full bg-border">
              <div className="h-full bg-primary" style={{ width: (report.total ? report.matched / report.total * 100 : 0) + '%' }} />
            </div>
            <p className="text-[13px] text-muted-foreground">
              {partial ? <>
                {report.total > report.matched && '游戏中 ' + (report.total - report.matched).toLocaleString() + ' 条保留原文，可稍后补译。'}
                {report.translations > report.matched && '包内 ' + (report.translations - report.matched).toLocaleString() + ' 条未匹配，不会安装。'}
              </> :
                report.status === 'version' ? '请核对版本差异，确认这是同一款游戏。' : '当前游戏原文与补丁匹配。'}
            </p>
          </section>
          {game.installed && <p className="mt-3 text-amber-800">将替换已安装的补丁，保留本机草稿。</p>}
          {partial && !!report.matched && <label className="mt-4 flex items-center gap-2">
            <input type="checkbox" className="size-4 accent-primary" checked={consent} disabled={busy || blocked}
              onChange={event => setConsent(event.target.checked)} />
            仅安装匹配的 {report.matched.toLocaleString()} 条译文
          </label>}
          {!report.matched && <p className="mt-3 text-destructive">没有可安装的译文。请核对游戏和补丁版本。</p>}
        </>
      ) : !error && <p role="status" className="my-5 text-muted-foreground">正在匹配游戏原文…</p>}
      {blocked && <p className="mt-3 text-destructive">请先查看兼容性详情，解决写入问题后重试。</p>}
      {error && <p role="alert" className="mt-3 text-destructive">{error}</p>}
      <div className="mt-5 flex justify-end gap-3">
        <Button variant="outline" disabled={busy} onClick={dismiss}>取消</Button>
        <Button disabled={!allowed} onClick={install}>{busy ? '正在安装…' : '确认安装'}</Button>
      </div>
    </Dialog>
  )
}
