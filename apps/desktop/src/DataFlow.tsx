import { useState } from 'react'
import { ChevronRight } from 'lucide-react'
import type { DataFlow } from './bridge'
import { cn } from './lib/utils'

export function hasFlow(flow?: DataFlow): flow is DataFlow {
  return !!flow && (flow.sites > 0 || flow.added > 0 || flow.truncated || flow.examples.length > 0)
}

function SourceExamples({ examples }: Pick<DataFlow, 'examples'>) {
  const [open, setOpen] = useState(false)
  if (!examples.length) return null
  return <div className="mt-2.5 border-t pt-2">
    <button type="button" aria-expanded={open} onClick={() => setOpen(!open)}
      className="flex w-full items-center gap-1 text-[13px] font-medium text-primary">
      <ChevronRight className={cn('size-4', open && 'rotate-90')} />
      {open ? '收起' : '查看'}来源示例（{examples.length} 条）
    </button>
    {open && <>
      <p className="mt-2 text-xs leading-5 text-muted-foreground">
        这里只展示部分原文和来源路径。待确认模板中的变量值不会自动加入译表。即使外层文字已有译文，游戏中也可能显示原文。
      </p>
      <ol aria-label="动态文本来源示例" tabIndex={0} className="mt-2 max-h-64 divide-y overflow-y-auto rounded-lg border bg-card px-3">
        {examples.map(({ kind, file, line, source, path }, index) => (
          <li key={index} className="space-y-1.5 py-3 text-xs leading-5 wrap-anywhere">
            <div className="flex flex-wrap items-center gap-1.5">
              <span className="rounded bg-accent px-1.5 font-medium text-accent-foreground">{kind}</span>
              <span className="text-muted-foreground"><bdi>{file}</bdi> · 第 {line} 行</span>
            </div>
            <p dir="auto" className="text-[13px] whitespace-pre-wrap">{source}</p>
            {!!path.length && <p className="font-mono text-muted-foreground">{path.join(' → ')}</p>}
          </li>
        ))}
      </ol>
    </>}
  </div>
}

export function DataFlowReport({ flow, count }: { flow: DataFlow; count: number }) {
  const { added, sites, resolved, partial, unknown, truncated } = flow
  // A partially resolved site may yield many new strings. Keep the denominators separate.
  const percent = sites ? Math.floor(resolved * 1000 / sites) / 10 : 0
  return <section aria-label="动态文本分析" className="mt-4 min-w-0 rounded-xl bg-background p-3.5 text-[13px]">
    <h3 className="font-semibold">动态文本分析</h3>
    <p className="mt-1 text-muted-foreground">
      常规提取 {(count - added).toLocaleString()} 条 · <span className="font-medium text-accent-foreground">追踪新增 {added.toLocaleString()} 条</span>
    </p>
    {sites > 0 && <div className="mt-3 text-xs tabular-nums">
      <p className="flex flex-wrap justify-between gap-1">
        {sites.toLocaleString()} 处动态显示位置<span>已解析 {percent}%</span>
      </p>
      <div className="my-2 flex h-1.5 overflow-hidden rounded-full bg-slate-300" aria-hidden="true">
        <span className="bg-primary" style={{ width: (resolved / sites * 100) + '%' }} />
        <span className="bg-amber-500" style={{ width: (partial / sites * 100) + '%' }} />
      </div>
      <div className="flex flex-wrap justify-between gap-1.5 text-muted-foreground">
        {([['已解析', resolved, 'bg-primary'], ['部分解析', partial, 'bg-amber-500'], ['未解析', unknown, 'bg-slate-400']] as const)
          .map(([label, value, color]) => <span key={label} className="flex items-center gap-1">
            <span aria-hidden="true" className={cn('size-1.5 rounded-full', color)} />{label} {value.toLocaleString()}
          </span>)}
      </div>
    </div>}
    {truncated && <p className="mt-2 text-xs leading-5 text-amber-800">达到分析上限，部分内容尚未核对。</p>}
    <SourceExamples examples={flow.examples} />
  </section>
}
