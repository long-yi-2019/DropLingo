import { useEffect, useState } from 'react'
import { ArrowLeft, Download, FolderOpen, History, PackageOpen, Play, Trash2 } from 'lucide-react'
import type { Backup, Bridge, Game, PackageOptions, PatchState, Task, Term } from './bridge'
import { Button } from './components/ui/button'
import { Dialog } from './components/ui/dialog'
import { describeError } from './workflow'

type Props = {
  api: Bridge
  game: Game
  task?: Task
  dismiss: () => void
  uninstall: () => void
  review: (path: string) => void
  restored: (message: string) => void
  complete: (draft: Task) => void
}
type Action = { kind: 'delete' | 'restore'; backup: Backup }
const date = (backup: Backup) => new Date(backup.created * 1000).toLocaleString('zh-CN', { hour12: false })

export function UninstallDialog({ api, game, dismiss, uninstall }: Pick<Props, 'api' | 'game' | 'dismiss' | 'uninstall'>) {
  const [status, setStatus] = useState<'checking' | 'compatible' | 'incompatible' | 'unknown'>('checking')
  useEffect(() => {
    let active = true
    async function check() {
      try {
        const patch = await api.patchState()
        if (active) setStatus(patch.canRestore ? 'compatible' : 'incompatible')
      } catch {
        if (active) setStatus('unknown')
      }
    }
    void check()
    return () => { active = false }
  }, [api, game])
  return (
    <Dialog title="卸载汉化补丁？" onDismiss={dismiss}
      description={'请先退出游戏。将移除「' + game.name + '」中的 DropLingo 补丁，保留游戏源文件和存档。'}>
      <p className={status === 'compatible' || status === 'checking' ? 'mt-3 text-sm' : 'mt-3 text-sm text-amber-800'}>
        {status === 'checking' && '正在核对本机备份…'}
        {status === 'compatible' && '卸载时会在本机备份补丁。游戏文本不变时，可在补丁管理中恢复最近 3 份备份。'}
        {status === 'incompatible' && '备份无法在当前版本直接恢复。建议先复制游戏目录，再卸载补丁。'}
        {status === 'unknown' && '无法确认备份能否恢复。建议先复制游戏目录，再卸载补丁。'}
      </p>
      <div className="mt-6 flex justify-end gap-3">
        <Button variant="outline" onClick={dismiss}>取消</Button>
        <Button variant="destructive" disabled={status === 'checking'} onClick={uninstall}>确认卸载</Button>
      </div>
    </Dialog>
  )
}

export function PatchManager({ api, game, task, dismiss, uninstall, review, restored, complete }: Props) {
  const [patch, setPatch] = useState<PatchState>()
  const [revision, setRevision] = useState(0)
  const [busy, setBusy] = useState('')
  const [error, setError] = useState('')
  const [feedback, setFeedback] = useState('')
  const [action, setAction] = useState<Action>()
  const [exporting, setExporting] = useState(false)
  const blocked = game.compatibility?.level === 'blocked'
  const full = game.installed && patch?.canExport

  useEffect(() => {
    let active = true
    api.patchState().then(
      result => { if (active) setPatch(result) },
      error => { if (active) setError(describeError(error, 'local')) },
    )
    return () => { active = false }
  }, [api, revision])

  function back() {
    setError('')
    setFeedback('')
    setAction(undefined)
    setExporting(false)
  }

  async function run(label: string, operation: () => Promise<void>) {
    if (busy) return
    setError('')
    setFeedback('')
    setBusy(label)
    try {
      await operation()
    } catch (error) {
      setError(describeError(error, 'local'))
    } finally {
      setBusy('')
    }
  }

  function confirm({ kind, backup }: Action) {
    if (kind === 'restore') {
      return run('正在恢复补丁', async () => {
        await api.restorePatch(backup.id)
        restored('已恢复备份中的 ' + backup.count.toLocaleString() + ' 条译文。')
      })
    }
    return run('正在删除备份', async () => {
      await api.deleteBackup(backup.id)
      back()
      setFeedback('已删除备份。')
      setPatch(undefined)
      setRevision(value => value + 1)
    })
  }

  return (
    <Dialog sheet title={exporting ? '导出补丁' : '补丁管理'} description={game.name + ' · ' + (game.compatibility?.version || '版本未知')}
      locked={!!busy} onDismiss={dismiss} className="patch-sheet w-[460px]">
      <fieldset disabled={!!busy} className="mt-4 grid min-w-0 gap-4">
        {exporting ? (
          <ExportForm terms={task?.options.terms ?? []} back={back} save={options => run('正在导出', async () => {
            if (await api.exportPackage(options)) {
              back()
              setFeedback(options.format === 'zip' ? '已导出独立 ZIP。' : '已导出 .dlpatch 补丁。')
            }
          })} />
        ) : action ? (
          <section className="grid gap-4">
            <h3 className="text-base font-semibold">{action.kind === 'restore' ? '恢复此备份？' : '删除此备份？'}</h3>
            <p>{date(action.backup)} · {action.backup.count.toLocaleString()} 条译文</p>
            <p className="text-muted-foreground">{action.kind === 'restore'
              ? '请退出游戏。将恢复备份中的汉化补丁，替换当前安装的内容。'
              : '删除后无法找回此备份。已安装的补丁和本机草稿会保留。'}</p>
            <div className="flex justify-end gap-3">
              <Button variant="outline" onClick={back}>取消</Button>
              <Button variant={action.kind === 'delete' ? 'destructive' : 'default'} onClick={() => confirm(action)}>
                {action.kind === 'delete' ? '确认删除' : '确认恢复'}
              </Button>
            </div>
          </section>
        ) : (
          <>
            <section className="rounded-xl bg-background p-4">
              <div className="flex items-center justify-between">
                <strong className="text-base">{game.installed
                  ? patch ? '已安装 ' + patch.count.toLocaleString() + ' 条译文' : '已安装补丁' : '尚未安装补丁'}</strong>
                {game.installed && <Button size="sm" variant="ghost" className="px-1 text-destructive" onClick={uninstall}>卸载汉化</Button>}
              </div>
              <div className="mt-3 grid grid-cols-2 gap-2">
                <Button disabled={!game.compatibility?.canLaunch} onClick={() => run('正在启动游戏', async () => {
                  await api.launchGame()
                  setFeedback('已启动游戏。安装或修改补丁前请先退出。')
                })}><Play />启动游戏</Button>
                <Button variant="outline" onClick={() => run('正在打开目录', () => api.openFolder())}>
                  <FolderOpen />打开游戏目录
                </Button>
              </div>
              {!game.compatibility?.canLaunch && <p className="mt-2 text-xs text-muted-foreground">重新选择游戏启动 EXE 后，即可从这里启动。</p>}
            </section>
            {blocked && <p className="text-destructive">写入已暂停。请查看兼容性详情并处理提示。</p>}
            {patch?.canComplete && (
              <div className="grid gap-1.5">
                <Button variant="outline" disabled={blocked || game.tasksUnavailable} onClick={() => run('正在建立专家草稿',
                  async () => complete(await api.completePatch()))}>补译缺失文本</Button>
                <p className="text-xs text-muted-foreground">在专家工作区新建草稿并锁定已导入的译文。可手动解锁，不会自动调用模型。</p>
              </div>
            )}
            {patch && game.installed && !patch.canRestore &&
              <p className="text-[13px] text-amber-800">补丁与当前游戏的文本或语境不匹配。请在原版本导出，或先备份游戏再更新补丁。</p>}
            {patch?.canRestore && !patch.canComplete && game.installed && patch.count < game.count &&
              <p className="text-[13px] text-amber-800">
                {game.tasks?.some(item => item.options.mode === 'expert')
                  ? '已有专家草稿，请先在专家工作区处理当前草稿。补译不会覆盖它。'
                  : '请先为当前游戏版本安装匹配的标准补丁，再补译缺失文本。'}
              </p>}
            <section>
              <div className="grid grid-cols-2 gap-2">
                <Button variant="outline" disabled={blocked} onClick={() => run('正在选择补丁', async () => {
                  const path = await api.choosePatch()
                  if (path) review(path)
                })}><PackageOpen />导入补丁</Button>
                <Button variant="outline" disabled={!full} onClick={() => { back(); setExporting(true) }}>
                  <Download />导出补丁
                </Button>
              </div>
              <p className="mt-2 text-xs text-muted-foreground">导入 .dlpatch 无需 API。{full ? '可导出标准包或独立 ZIP。' : '完整安装全部译文后可导出。'}</p>
            </section>
            <section className="border-t pt-4">
              <h3 className="flex items-center gap-2 font-semibold"><History className="size-4 text-primary" />最近备份</h3>
              <p className="mt-1 text-[13px] text-muted-foreground">本机保留最近 3 份。恢复前请退出游戏。</p>
              {patch ? patch.backups.length ? (
                <ul className="mt-2 divide-y">
                  {patch.backups.map(backup => (
                    <li key={backup.id} className="flex items-center gap-1 py-2">
                      <div className="grow text-[13px]">
                        <p>{date(backup)}</p>
                        <p className="text-muted-foreground">{backup.count.toLocaleString()} 条译文
                          {!backup.compatible && <span className="text-amber-800"> · 与当前版本不兼容</span>}
                        </p>
                      </div>
                      {backup.compatible && <Button size="sm" variant="outline" disabled={blocked}
                        onClick={() => { back(); setAction({ kind: 'restore', backup }) }}>恢复</Button>}
                      <Button size="icon" variant="ghost" aria-label="删除备份" title="删除备份"
                        onClick={() => { back(); setAction({ kind: 'delete', backup }) }}><Trash2 /></Button>
                    </li>
                  ))}
                </ul>
              ) : <p className="mt-3 rounded-lg bg-background p-3 text-center text-muted-foreground">暂无备份</p> :
                error ? <Button size="sm" variant="link" onClick={() => { setError(''); setRevision(revision + 1) }}>重试读取</Button>
                  : <p role="status" className="mt-3 text-muted-foreground">正在读取补丁…</p>}
            </section>
          </>
        )}
      </fieldset>
      {(busy || feedback) && <p role="status" className="mt-3 rounded-lg bg-accent p-3 text-accent-foreground">{busy ? busy + '…' : feedback}</p>}
      {error && <p role="alert" className="mt-3 rounded-lg bg-red-50 p-3 text-destructive">{error}</p>}
    </Dialog>
  )
}

function ExportForm({ terms, save, back }: { terms: Term[]; save: (options: PackageOptions) => void; back: () => void }) {
  const [author, setAuthor] = useState('')
  const [version, setVersion] = useState('1.0')
  const [includeTerms, setIncludeTerms] = useState(false)
  const [format, setFormat] = useState<PackageOptions['format']>('dlpatch')
  const standard = format === 'dlpatch'
  return (
    <>
      <Button variant="link" size="sm" className="w-fit px-0" onClick={back}><ArrowLeft />返回补丁管理</Button>
      <div className="grid gap-3">
        <label className="flex items-center gap-2">
          <input type="radio" name="format" className="size-4 accent-primary" checked={standard} onChange={() => setFormat('dlpatch')} />
          标准 .dlpatch · 用 DropLingo 安装
        </label>
        <label className="flex items-center gap-2">
          <input type="radio" name="format" className="size-4 accent-primary" checked={!standard} onChange={() => setFormat('zip')} />
          独立 ZIP · 无需安装工具
        </label>
      </div>
      <div className="grid grid-cols-2 gap-3">
        <label className="grid gap-1.5">作者<input className="field" maxLength={128} placeholder="可选" value={author} onChange={e => setAuthor(e.target.value)} /></label>
        <label className="grid gap-1.5">补丁版本<input className="field" maxLength={128} value={version} onChange={e => setVersion(e.target.value)} /></label>
      </div>
      {standard && !!terms.length && <label className="flex items-center gap-2">
        <input type="checkbox" className="size-4 accent-primary" checked={includeTerms} onChange={e => setIncludeTerms(e.target.checked)} />
        附带当前档位的 {terms.length} 条术语及备注
      </label>}
      <p className="text-[13px] leading-relaxed text-muted-foreground">仅分享有权分发的译文和游戏内容。{standard
        ? '标准包会在安装时匹配游戏原文。' : '独立 ZIP 用内置字体替换本机字体，保留游戏原字体选项。'}</p>
      <Button disabled={!version.trim()} onClick={() => save({
        format, author: author.trim(), patchVersion: version.trim(), terms: standard && includeTerms ? terms : [],
      })}>保存到本机</Button>
    </>
  )
}
