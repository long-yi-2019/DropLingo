import type { DisplayCoverage } from './bridge'
import { Button } from './components/ui/button'

const reasons = { reuse: '复用译文', dictionary: '界面词典', pending: '待补译', conflict: '检查语境' }

export function DisplayCheck({ data, disabled, confirm, setConfirm, repair, inputs, setInputs, go }: {
  inputs: Map<string, string>, setInputs: (drafts: Map<string, string>) => void, go: (page: number) => void,
  data: DisplayCoverage, disabled: boolean, confirm: boolean, setConfirm: (on: boolean) => void,
  repair: (edits: Record<string, string>) => void,
}) {
  const page = data.page ?? 0
  const pages = Math.ceil(data.missing / 256)
  // A blank override is an explicit skip. Never send drafts from other pages.
  const edits = Object.fromEntries(data.rows.filter(r => inputs.has(r.source)).map(r => [r.source, inputs.get(r.source)!]))
  const count = data.rows.filter(r => (inputs.get(r.source) ?? r.target).trim()).length
  return <section aria-label="界面文字覆盖" className="mt-4 rounded-xl border p-4 text-sm">
    <h3 className="font-medium">界面文字覆盖</h3>
    <p className="mt-1">已覆盖 {data.covered} 条 · 缺少 {data.missing} 条 · 原样保留 {data.unchanged} 条</p>
    {data.missing > 0 && <>
      <p className="mt-1 text-muted-foreground">可复用 {data.reused} · 词典 {data.dictionary} · 需核对 {data.conflicts} · 待补译 {data.pending}</p>
      <p className="my-2 text-xs leading-5 text-muted-foreground">
        按界面最终显示的大小写检查。可填写或修改译文，清空译文可跳过该条。相同原文在全游戏共用一条译文。
        {pages > 1 && '每页最多 256 条，切换页面保留草稿，每次只补全当前页。'}
      </p>
      {data.blocked && <p className="mt-2 text-amber-800">{data.blocked}</p>}
      {!data.ticket && <p className="my-2 text-xs">当前结果只读，请重新检查后再试。</p>}
      {pages > 1 && !!data.ticket && <nav aria-label="界面补译翻页" className="my-2 flex items-center justify-between gap-1">
        <Button variant="outline" size="sm" disabled={disabled || confirm || page === 0} onClick={() => go(page - 1)}>上一页</Button>
        <span className="text-xs">第 {page + 1} / {pages} 页</span>
        <Button variant="outline" size="sm" disabled={disabled || confirm || page + 1 >= pages} onClick={() => go(page + 1)}>下一页</Button>
      </nav>}
      <ul key={page} className="max-h-60 divide-y overflow-y-auto">
        {data.rows.map(r => <li key={r.source} className="py-2">
          <div className="break-all text-xs text-muted-foreground">{reasons[r.kind]} · {r.file} 第 {r.line} 行</div>
          <div className="mt-1 whitespace-pre-wrap break-words">{r.source}</div>
          <textarea className="mt-1 block w-full resize-y rounded-md border bg-background px-2 py-1.5"
            aria-label={'补译 ' + r.source} placeholder="输入中文译文" rows={1} maxLength={8192}
            disabled={disabled || confirm || !data.ticket} value={inputs.get(r.source) ?? r.target}
            onChange={e => {
              const next = new Map(inputs)
              if (e.target.value === r.target) next.delete(r.source)
              else next.set(r.source, e.target.value)
              setInputs(next)
            }} />
        </li>)}
      </ul>
      {!!data.ticket && (confirm ? <div className="mt-3 space-y-2">
        <p>请先退出游戏。将备份当前补丁，只写入本页缺项，不调用模型。原有译文和工作区保持不变。重新发布整份译稿可能覆盖本次补全内容。</p>
        <div className="flex justify-end gap-2">
          <Button variant="outline" onClick={() => setConfirm(false)}>取消</Button>
          <Button onClick={() => repair(edits)}>确认补全 {count} 条</Button>
        </div>
      </div> : <Button className="mt-3" onClick={() => setConfirm(true)} disabled={disabled || !count}>补全界面文字</Button>)}
    </>}
  </section>
}
