import { useRef, useState, type ReactNode } from 'react'
import { Copy, Download, FileJson, Plus, Trash2, Upload } from 'lucide-react'
import { Button } from './components/ui/button'
import { Dialog } from './components/ui/dialog'

type Transfer<T> = {
  name: string
  items: T[]
  setItems: (items: T[]) => void
  limit: number
  example: string
  parse: (entry: unknown) => T
  validate: (items: T[]) => string | undefined
  save: (items: T[]) => Promise<boolean>
}

function JsonDialog<T>({ name, items, setItems, limit, example, parse, validate, save, exporting, close }:
  Transfer<T> & { exporting: boolean, close: () => void }) {
  const [text, setText] = useState(() => exporting ? JSON.stringify(items, null, 2) : '')
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const area = useRef<HTMLTextAreaElement>(null)
  const fileInput = useRef<HTMLInputElement>(null)

  async function perform(action: 'copy' | 'save' | 'import' | 'read') {
    setBusy(true)
    setError('')
    try {
      if (action === 'copy') {
        area.current?.select()
        await navigator.clipboard.writeText(text)
        close()
      } else if (action === 'save') {
        if (await save(items)) close()
      } else if (action === 'read') {
        const file = fileInput.current?.files?.[0]
        if (file && file.size > 16 * 1024 * 1024) throw new Error('请选择不超过 16 MB 的' + name + '文件。')
        if (file) setText(await file.text())
      } else {
        let data: unknown
        try { data = JSON.parse(text) }
        catch { throw new Error('JSON 格式错误，请检查引号和逗号。') }
        if (!Array.isArray(data) || !data.length || data.length > limit) {
          throw new Error('请输入 1 至 ' + limit.toLocaleString() + ' 条' + name + '的 JSON 数组。')
        }
        const combined = [...items, ...data.map(parse)]
        const problem = validate(combined)
        if (problem) throw new Error(problem)
        setItems(combined)
        close()
      }
    } catch (error) {
      setError(action === 'copy' ? '无法访问剪贴板，请选中后按 Ctrl+C。' : (error as Error).message)
    } finally {
      setBusy(false)
    }
  }
  return (
    <Dialog title={(exporting ? '导出' : '导入') + name} locked={busy} onDismiss={close}
      description={exporting ? '可复制内容或另存为 JSON 文件。' : '选择 JSON 文件或粘贴数组。导入将按顺序追加新条目。'}>
      <textarea ref={area} className="field my-4 w-full font-mono text-xs" aria-label={name + ' JSON'} rows={10}
        readOnly={exporting || busy} value={text} placeholder={example} onChange={e => setText(e.target.value)} />
      {error && <p className="mb-3 text-destructive" role="alert">{error}</p>}
      <div className="flex justify-end gap-2">
        <input type="file" className="hidden" ref={fileInput} accept=".json,application/json" onChange={() => perform('read')} />
        <Button variant="outline" disabled={busy} onClick={() => exporting ? perform('copy') : fileInput.current?.click()}>
          {exporting ? <><Copy />复制</> : <><FileJson />选择文件</>}
        </Button>
        <Button disabled={busy || !text.trim()} onClick={() => perform(exporting ? 'save' : 'import')}>
          {exporting ? '另存为文件' : '确认导入'}
        </Button>
      </div>
    </Dialog>
  )
}

type Props<T> = Transfer<T> & {
  blank: T
  title: string
  empty: string
  hint?: string
  children: (item: T, number: number, modify: (fields: Partial<T>) => void) => ReactNode
}

const groupSize = 40
export function OptionsList<T>({ title, blank, empty, hint, children, ...transfer }: Props<T>) {
  const { name, items, setItems, limit, validate } = transfer
  const [dialog, setDialog] = useState<'import' | 'export'>()
  const [index, setIndex] = useState(0)
  const list = useRef<HTMLDivElement>(null)
  const start = Math.min(index, Math.max(0, Math.floor((items.length - 1) / groupSize) * groupSize))
  function add() {
    setIndex(Math.floor(items.length / groupSize) * groupSize)
    setItems([...items, blank])
    requestAnimationFrame(() => list.current?.lastElementChild?.querySelector<HTMLInputElement>('input:not([type=checkbox])')?.focus())
  }
  return (
    <section className="flex min-h-0 flex-col rounded-xl border bg-card shadow-card">
      <div className="flex items-center gap-2 border-b px-4 py-2.5">
        <h2 className="mr-auto font-semibold">{title} · {items.length}</h2>
        <Button size="sm" variant="ghost" onClick={() => setDialog('import')}><Upload />导入 JSON</Button>
        <Button size="sm" variant="ghost" disabled={!items.length || !!validate(items)} onClick={() => setDialog('export')}>
          <Download />导出 JSON
        </Button>
        <Button size="sm" variant="outline" onClick={add} disabled={items.length >= limit}><Plus />添加{name}</Button>
      </div>
      {hint && <p className="border-b bg-background px-4 py-2 text-[13px] text-muted-foreground">{hint}</p>}
      <div key={start} ref={list} className="min-h-0 grow divide-y overflow-y-auto">
        {!items.length && <p className="mt-12 text-center text-muted-foreground">{empty}</p>}
        {items.slice(start, start + groupSize).map((item, i) => {
          const index = start + i
          return (
            <div key={index} className="flex items-center gap-2 p-3">
              {children(item, index + 1, fields =>
                setItems(items.map((entry, j) => j === index ? { ...entry, ...fields } : entry)))}
              <Button size="icon" variant="ghost" aria-label={'删除' + name + ' ' + (index + 1)}
                onClick={() => setItems(items.filter((_, j) => j !== index))}><Trash2 /></Button>
            </div>
          )
        })}
      </div>
      {items.length > groupSize && (
        <div className="flex items-center justify-end gap-2 border-t px-3 py-1 text-xs">
          {start + 1} – {Math.min(start + groupSize, items.length)}
          <Button size="sm" variant="ghost" disabled={!start} onClick={() => setIndex(start - groupSize)}>上一页</Button>
          <Button size="sm" variant="ghost" disabled={start + groupSize >= items.length} onClick={() => setIndex(start + groupSize)}>下一页</Button>
        </div>
      )}
      {dialog && <JsonDialog {...transfer} exporting={dialog === 'export'} close={() => setDialog(undefined)} />}
    </section>
  )
}
