import { ArrowRight } from 'lucide-react'
import type { Bridge, Rule } from './bridge'
import { Input } from './components/ui/input'
import { OptionsList } from './OptionsList'

const limit = 500
const blank: Rule = { stage: 'post', from: '', to: '', sourceContains: '', speaker: '', enabled: true }

export function validateRules(rules: Rule[]) {
  if (rules.length > limit) return '翻译规则最多 500 条。'
  for (const [i, rule] of rules.entries()) {
    if ([...rule.from].length > 256 || [...rule.to].length > 256 ||
        [...rule.sourceContains].length > 128 || [...rule.speaker].length > 128) {
      return '第 ' + (i + 1) + ' 条规则过长。查找和替换限 256 字，条件各限 128 字。'
    }
    if (!rule.enabled) continue
    if (!rule.from.trim() || !rule.to.trim()) return '请补全第 ' + (i + 1) + ' 条规则的查找和替换文本。'
    if (/[0-9\[{%\\]|\p{Cc}/u.test(rule.from + rule.to)) {
      return '第 ' + (i + 1) + ' 条规则的查找和替换不能含数字、控制符或 [ { % \\。'
    }
  }
}

function parseRule(entry: unknown): Rule {
  const { stage, from, to, enabled = true, sourceContains = '', speaker = '' } = (entry ?? {}) as Partial<Rule>
  if ((stage !== 'pre' && stage !== 'post') || typeof from !== 'string' || typeof to !== 'string' ||
    typeof enabled !== 'boolean' || typeof sourceContains !== 'string' || typeof speaker !== 'string') {
    throw new Error('规则需指定阶段 stage（pre 或 post）、查找文本 from 和替换文本 to。条件应为文本，enabled 应为布尔值。')
  }
  return { stage, from, to, enabled, sourceContains, speaker }
}

export function ExpertRules({ api, rules, update }: {
  api: Bridge, rules: Rule[], update: (rules: Rule[]) => void
}) {
  return (
    <OptionsList items={rules} setItems={update} name="规则" title="翻译规则" limit={limit}
      empty="添加译前或译后规则，统一称呼和固定用语。"
      hint="按字面替换，同一位置优先匹配最长文本。条件留空时匹配全部条目。保存后对后续翻译生效。"
      example='[{"stage":"post","from":"爱丽丝","to":"艾莉丝"}]'
      blank={blank} parse={parseRule} validate={validateRules} save={items => api.exportRules(items)}>
      {(rule, n, modify) => (
        <div className="grid min-w-0 grow grid-cols-[5rem_1fr_auto_1fr] items-center gap-2">
          <select className="field" aria-label={'阶段 ' + n} value={rule.stage}
            onChange={e => modify({ stage: e.target.value as Rule['stage'] })}>
            <option value="pre">译前</option><option value="post">译后</option>
          </select>
          <Input className="h-9" aria-label={'查找 ' + n} placeholder="查找" value={rule.from}
            maxLength={256} onChange={e => modify({ from: e.target.value })} />
          <ArrowRight className="size-4 text-muted-foreground" />
          <Input className="h-9" aria-label={'替换为 ' + n} placeholder="替换为" value={rule.to}
            maxLength={256} onChange={e => modify({ to: e.target.value })} />
          <label className="flex items-center gap-2 pl-1 text-[13px]">
            <input type="checkbox" aria-label={'启用规则 ' + n} checked={rule.enabled}
              onChange={e => modify({ enabled: e.target.checked })} />
            启用
          </label>
          <label className="flex items-center gap-2 text-[13px] whitespace-nowrap text-muted-foreground">
            原文包含
            <Input className="h-8 text-foreground" aria-label={'原文包含 ' + n} placeholder="可选" maxLength={128}
              value={rule.sourceContains} onChange={e => modify({ sourceContains: e.target.value })} />
          </label>
          <label className="col-start-4 flex items-center gap-2 text-[13px] whitespace-nowrap text-muted-foreground">
            说话人
            <Input className="h-8 text-foreground" aria-label={'说话人 ' + n} placeholder="可选" maxLength={128}
              value={rule.speaker} onChange={e => modify({ speaker: e.target.value })} />
          </label>
        </div>
      )}
    </OptionsList>
  )
}
