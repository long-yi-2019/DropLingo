import type { Bridge, Options, Term } from './bridge'
import { Input } from './components/ui/input'
import { OptionsList } from './OptionsList'
import { validateRules } from './ExpertRules'
import { validateNotes } from './ExpertMemory'
import { ReviewSettings, styles } from './Modes'
import { SharedUi } from './TranslationMemory'

const limits = [
  { key: 'budget', name: '上下文预算', min: 512, max: 16384 },
  { key: 'batchSize', name: '每批条数', min: 1, max: 64 },
  { key: 'concurrency', name: '并发数', min: 1, max: 8 },
] as const

const recoveryLimits = [
  { key: 'repairRetries', name: '修复重试次数', min: 0, max: 2 },
  { key: 'breakerThreshold', name: '熔断阈值', min: 2, max: 10 },
] as const

const recoveryDefaults = { repairRetries: 2, breakerThreshold: 3, autoRepair: true }
type Props = { options: Options, update: (options: Partial<Options>) => void }

function validateTerms(terms: Term[]) {
  if (terms.length > 2000) return '术语最多 2,000 条。'
  const sources = new Set<string>()
  for (const [index, term] of terms.entries()) {
    if (!term.source.trim() || !term.target.trim()) return '请补全第 ' + (index + 1) + ' 条术语。'
    if (sources.has(term.source.trim())) return '术语原文重复，请检查「' + term.source + '」。'
    sources.add(term.source.trim())
    if (term.source.length > 256 || term.target.length > 256 || term.note.length > 512 ||
      term.alternatives.length > 12 || term.alternatives.some(a => a.length > 256)) return '术语或备注过长。'
  }
}

export function validateOptions(options: Options) {
  const values = { ...recoveryDefaults, ...options }
  for (const { key, name, min, max } of [...limits, ...recoveryLimits]) {
    const value = values[key]
    if (!Number.isInteger(value) || value < min || value > max) return name + '应为 ' + min + ' 至 ' + max + ' 的整数。'
  }
  return validateTerms(options.terms) ?? validateRules(options.rules) ?? validateNotes(options.memoryNotes)
}

export function Preferences({ options, update, promptVersion }: Props & { promptVersion: string | null }) {
  const values = { ...recoveryDefaults, ...options }
  return (
    <section className="grid content-start gap-4 overflow-y-auto rounded-xl border bg-card p-5 shadow-card">
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
        <label className="flex items-center gap-3 font-semibold">
          翻译风格
          <select className="field font-normal" value={options.style} onChange={e => update({ style: e.target.value })}>
            {styles.map(style => <option key={style}>{style}</option>)}
          </select>
        </label>
        <label className="ml-auto flex items-center gap-2">
          <input type="checkbox" checked={options.examples} onChange={e => update({ examples: e.target.checked })} />
          附带翻译示例
        </label>
      </div>
      <ReviewSettings options={options} update={update} />
      <div className="flex flex-wrap items-center gap-x-5 gap-y-1">
        <label className="flex items-center gap-2">
          <input type="checkbox" checked={options.compactContext} onChange={e => update({ compactContext: e.target.checked })} />
          精简上下文
        </label>
        <label className="flex items-center gap-2">
          <input type="checkbox" checked={options.semanticReview} onChange={e => update({ semanticReview: e.target.checked })} />
          语义检查
        </label>
        <p className="text-xs text-muted-foreground">精简时按文本类型筛选背景、术语和记忆。语义检查在本地标记疑点，配合 AI 自动校对可能增加请求。</p>
      </div>
      <div className="grid grid-cols-3 gap-4">
        {[...limits, ...recoveryLimits].map(({ key, name, min, max }) => {
          const value = values[key]
          return (
            <label className="grid gap-2" key={key}>
              <span>{name} <span className="text-xs text-muted-foreground">{min} – {max}</span></span>
              <Input aria-label={name} type="number" min={min} max={max} value={Number.isNaN(value) ? '' : value}
                onChange={e => update({ [key]: e.target.valueAsNumber })} />
            </label>
          )
        })}
        <label className="flex items-center gap-2 self-end py-2">
          <input type="checkbox" checked={values.autoRepair}
            onChange={e => update({ autoRepair: e.target.checked })} />
          自动集中补译
        </label>
        <p className="col-span-full text-xs leading-relaxed text-muted-foreground">
          格式异常时先按次数重试。自动集中补译会在初译后再尝试一次，可能增加费用。连续异常达到熔断阈值后暂停请求，倒计时结束自动重试。
        </p>
      </div>
      <div className="flex flex-wrap items-center gap-x-5 gap-y-1">
        <label className="flex items-center gap-2">
          <input type="checkbox" checked={options.warmup} onChange={e => update({ warmup: e.target.checked })} />
          首批缓存预热
        </label>
        <label className="flex items-center gap-2">
          <input type="checkbox" checked={options.reuse} onChange={e => update({ reuse: e.target.checked })} />
          复用匹配译文
        </label>
        <SharedUi checked={options.sharedUi} disabled={!options.reuse} change={sharedUi => update({ sharedUi })} />
        <p className="text-xs text-muted-foreground">预热时先发一批，服务明确报告零命中时再单发一批，随后逐步并发，不额外发请求。重译跳过本地缓存。</p>
        {options.memorySource && <p className="text-xs text-muted-foreground">
          {options.references ? '已启用相似译文参考。翻译时会将匹配的旧原文和译文发送给模型。'
            : '未启用相似译文参考。可在导入旧项目时选择。'}
        </p>}
      </div>
      <div className="grid grid-cols-2 gap-4">
        <label className="grid gap-2">自定义提示词
          <textarea className="field" rows={5} maxLength={2000} value={options.prompt}
            placeholder="选填。例如，旁白用书面语，对话保持口语化。" onChange={e => update({ prompt: e.target.value })} />
        </label>
        <label className="grid gap-2">故事背景
          <textarea className="field" rows={5} maxLength={2000} value={options.world}
            placeholder="输入世界观，或使用 AI 分析游戏。" onChange={e => update({ world: e.target.value })} />
        </label>
      </div>
      <p className="flex flex-wrap items-center justify-between gap-2 text-[13px] text-muted-foreground">
        <span>留空即可使用内置提示词。配置保存在本机，仅用于后续翻译。已译内容可选中重译。</span>
        <span>{promptVersion ? '模板版本 ' + promptVersion : '旧版模板'}</span>
      </p>
    </section>
  )
}

function parseTerm(entry: unknown): Term {
  const { source, target, note = '', alternatives = [], kind = 'term' } = (entry ?? {}) as Partial<Term>
  if (typeof source !== 'string' || typeof target !== 'string' || typeof note !== 'string' ||
    !Array.isArray(alternatives) || !alternatives.every(a => typeof a === 'string') ||
    !['term', 'character'].includes(kind)) throw new Error('每条术语需包含 source 和 target，类型仅支持 term 或 character。')
  return { source, target, note, alternatives, kind }
}

export function Glossary({ api, options: { terms }, update }: Props & { api: Bridge }) {
  return (
    <OptionsList<Term> items={terms} setItems={terms => update({ terms })} name="术语" title="术语与角色" limit={2000}
      empty="可添加角色称谓、专有名词，或用 AI 分析生成建议。" example='[{"source":"Alice","target":"爱丽丝"}]'
      blank={{ source: '', target: '', alternatives: [], kind: 'term', note: '' }}
      parse={parseTerm} validate={validateTerms} save={items => api.exportTerms(items)}>
      {(t, n, modify) => {
        const label = t.kind === 'character' ? '角色语气与背景' : '使用说明'
        return (
          <div className="grid min-w-0 grow grid-cols-[5rem_1fr_1fr_1.6fr] items-center gap-2">
            <select className="field" value={t.kind} aria-label={'类型 ' + n}
              onChange={e => modify({ kind: e.target.value as Term['kind'] })}>
              <option value="term">术语</option><option value="character">角色</option>
            </select>
            <Input aria-label={'原文 ' + n} placeholder="原文" maxLength={256} value={t.source}
              onChange={e => modify({ source: e.target.value })} />
            <Input aria-label={'译名 ' + n} placeholder="译名" maxLength={256} value={t.target}
              onChange={e => modify({ target: e.target.value })} />
            <textarea rows={1} className="field" aria-label={label + ' ' + n} placeholder={label} maxLength={512}
              value={t.note} onChange={e => modify({ note: e.target.value })} />
          </div>
        )
      }}
    </OptionsList>
  )
}
