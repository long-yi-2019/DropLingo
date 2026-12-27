import type { LibraryApi } from './library'
import { Channel, invoke } from '@tauri-apps/api/core'
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { open } from '@tauri-apps/plugin-dialog'

export type Policy = {
  inputPrice: number
  cachedPrice: number | null
  outputPrice: number
  tokenLimit: number
  costLimit: number
}
export type StageUsage = {
  requests: number
  input: number
  output: number
  cached: number
  reportedInput: number
  unknown: number
  retries: number
  throttled: number
  elapsedMs: number
  cost: number
  saved: number
  pending: number
  unpriced: number
}
export type Usage = Omit<StageUsage, 'unpriced'> & {
  stages?: Partial<Record<'analyze' | 'translate' | 'review' | 'polish', StageUsage>>
  reservedTokens: number
  reservedCost: number
  blocked: boolean
  unpriced?: number
  unreserved?: number
}
export type MemoryNote = { id: number; text: string }
export type MemoryPage = { total: number; rows: (MemoryNote & { source: string; speaker: string; scene: string })[] }
export type Settings = {
  policy?: Policy
  baseUrl: string
  model: string
  hasKey: boolean
  rememberKey: boolean
  configured: boolean
}
export type SettingsInput = Pick<Settings, 'baseUrl' | 'model' | 'rememberKey' | 'policy'> & { apiKey: string }
export type Mode = 'fast' | 'quality' | 'expert'
export type Term = {
  source: string
  target: string
  alternatives: string[]
  note: string
  kind: 'character' | 'term'
}
export type Analysis = { terms: Term[]; world: string; usage?: Usage; cached?: boolean }
export type Rule = {
  stage: 'pre' | 'post'
  from: string
  to: string
  enabled: boolean
  sourceContains: string
  speaker: string
}
export type Recovery = { repaired: number; queued: number; unresolved: number; waitSeconds: number }
export type Options = {
  repairRetries?: number
  breakerThreshold?: number
  autoRepair?: boolean
  mode: Mode
  style: string
  prompt: string
  terms: Term[]
  world: string
  budget: number
  batchSize: number
  concurrency: number
  memory: boolean
  memoryNotes: MemoryNote[]
  warmup: boolean
  reuse: boolean
  sharedUi: boolean
  memorySource: string
  references: boolean
  compactContext: boolean
  semanticReview: boolean
  review: boolean
  polish: boolean
  rules: Rule[]
  examples: boolean
}
export type MemorySource = {
  id: string
  name: string
  history: boolean
  current: boolean
  done: number
  total: number
}
export type MemoryPreview = {
  reusable: number
  review: number
  modified: number
  added: number
  removed: number
  protected: number
  total: number
  options: Options
}
export type Task = {
  recovery?: Recovery
  calibration?: boolean
  forecast?: Forecast | null
  refused?: number
  usage?: Usage
  reused?: number
  options: Options
  promptVersion: string | null
  promptMatches: boolean
  done: number
  total: number
  installed: boolean
  flagged: number
  corrected?: number
  stage?: string
  stageDone?: number
  stageTotal?: number
  compatible: boolean
  sourceMatches: boolean
  warnings?: string[]
}
export type Row = {
  id: number
  source: string
  target: string
  originalTarget: string
  speaker: string
  scene: string
  ambiguous: boolean
  locked: boolean
  issue: string
}
export type Page = { total: number; rows: Row[] }
export type Filter = 'all' | 'pending' | 'done' | 'locked' | 'flagged' | 'corrected' | 'refused'
export type Query = { query: string; filter: Filter; scene: string; offset: number; limit: number }
export type Estimate = {
  requests: number
  tokens: number
  input: number
  output: number
  seconds: number
  problem: string
}
export type Forecast = Estimate & {
  cached: number | null
  samples: number
  current: number
  timeError: number
  tokenError: number
  remaining: number
}
export type Calibration = { batches: number; tokens: number; requests: number }
export type DisplayFinding = {
  file: string; line: number; source: string; kind: 'skip' | 'risk' | 'review'
  valueType: string; origin: string; reason: string; candidates: string[]
}
export type TranslationState = {
  sites: number; lookup: number; raw: number; mixed: number; unknown: number
  checked: boolean; covered: number; ineffective: number; missing: number; unverified: number
  skipped?: number; risks?: number; findings?: DisplayFinding[]
  repairable: number; repaired: number
  examples: {
    file: string; line: number; source: string; state: 'raw' | 'lookup' | 'mixed' | 'unknown'
    reason: string; before: string; after: string
  }[]
}
export type DisplayCoverage = {
  page?: number
  covered: number; unchanged: number; missing: number; pending: number; conflicts: number
  reused: number; dictionary: number; ticket: string; blocked?: string
  rows: { source: string; target: string; kind: 'reuse' | 'dictionary' | 'conflict' | 'pending'; file: string; line: number }[]
}

export type Integrity = {
  display?: DisplayCoverage
  translationState?: TranslationState
  total: number; missingKeys: number; supplemental: number; uncertain: number; fallbacks: number; uncheckedFonts: number
  playback: null | {
    menu: boolean; opening: boolean; input: boolean; dialogue: boolean; complete: boolean
    layouts: number; missing: number; italic: number; missingChars: string
  }
  note: string; unmatched: number; repairable: number; ticket: string
}

export type DataFlow = {
  sites: number
  resolved: number
  partial: number
  unknown: number
  added: number
  truncated: boolean
  examples: { file: string; line: number; source: string; path: string[]; kind: string }[]
}

export type NativeChinese = {
  status: 'likely' | 'partial' | 'unknown' | 'none'
  language: string
  storyTotal: number
  storyMatched: number
  storyTranslated: number
  stringsMatched: number
  stringsTranslated: number
  empty: number
  unchanged: number
  hasSwitch: boolean
  hasFont: boolean
  limited: boolean
}

export type Compatibility = {
  nativeChinese?: NativeChinese
  translationState?: TranslationState
  flow?: DataFlow
  supplemental?: number
  supplementalOccurrences?: number
  uncertain?: number
  fallbackCount?: number
  uncheckedFonts?: number
  level: 'ok' | 'warning' | 'blocked'
  engine: string
  version: string
  title: string
  checks: { level: string; label: string; detail: string }[]
  canLaunch: boolean
  occurrences: number
  unique: number
  excluded: string[]
  estimates: Partial<Record<Mode, Estimate>>
}
export type FontSettings = Record<'dialogue' | 'name' | 'choice' | 'interface', { font: string; scale: number }>
export type FontInfo = { font: string; name: string; source: string; chinese: boolean }
export type FontCheck = { font: string; missing: string; count: number; recommended: string }
export type FontState = { settings: FontSettings; fonts: FontInfo[] }
export type PackageMetadata = { gameName: string; gameVersion: string; author: string; patchVersion: string }
export type PackagePreview = {
  metadata: PackageMetadata
  status: 'exact' | 'version' | 'partial'
  matched: number
  total: number
  translations: number
  terms: number
  digest: string
}
export type PackageOptions = { author: string; patchVersion: string; format: 'dlpatch' | 'zip'; terms: Term[] }
export type Backup = { id: string; count: number; created: number; compatible: boolean }
export type PatchState = { count: number; backups: Backup[]; canComplete: boolean; canExport: boolean; canRestore: boolean }
export type Game = {
  integrity?: Integrity
  compatibility?: Compatibility
  usage?: Usage
  name: string
  path: string
  count: number
  installed: boolean
  warnings: string[]
  archives?: number
  compiled?: number
  tokens?: number
  candidateCount?: number
  analysisCalls?: number
  tasks?: Task[]
  tasksUnavailable?: boolean
}
export type PreviewLine = { id: number; speaker: string | null; source: string; target: string }
export type Progress = {
  preview?: PreviewLine[]
  recovery?: Recovery
  forecast?: Forecast | null
  usage?: Usage
  reused?: number
  done: number
  total: number
  checking?: boolean
  stage?: 'checking' | 'translating' | 'repairing' | 'cooldown' | 'review' | 'consistency' | 'polish' | 'publishing'
  corrected?: number
  flagged?: number
  pipelineDone?: number
  pipelineTotal?: number
}
export type ScanProgress = { done: number; total: number; stage: 'archives' | 'scripts' | 'extract' }
export type Translation = { count: number; patch: string; warnings: string[] }

export interface Bridge {
  getSettings(): Promise<Settings>
  saveSettings(input: SettingsInput): Promise<Settings>
  testConnection(input: SettingsInput): Promise<void>
  chooseGame(directory: boolean): Promise<string | null>
  choosePatch(): Promise<string | null>
  chooseFont(): Promise<string | null>
  onDrop(listener: (path: string) => void, hover: (over: boolean) => void): Promise<() => void>
  scan(path: string, onProgress: (p: ScanProgress) => void): Promise<Game>
  analyze(force?: boolean): Promise<Analysis>
  clearAnalysis(): Promise<boolean>
  getUsage(): Promise<Usage>
  resetUsage(expected: Usage): Promise<void>
  memories(offset: number, limit: number): Promise<MemoryPage>
  memorySources(mode: Mode): Promise<MemorySource[]>
  memoryPreview(mode: Mode, id: string): Promise<MemoryPreview>
  forgetMemory(mode: Mode, id: string): Promise<void>
  tasks(): Promise<Task[]>
  forecast(options: Options, resume: boolean, includeAnalysis: boolean): Promise<Forecast>
  translate(onProgress: (p: Progress) => void, options: Options, resume: boolean, calibration?: Calibration, preview?: boolean): Promise<Task>
  setPreview(enabled: boolean): Promise<void>
  prepareExpert(options: Options, resume: boolean, replace?: boolean): Promise<Task>
  saveOptions(options: Options): Promise<Task>
  rows(query: Query): Promise<Page>
  refusedRows(mode: Mode, offset: number): Promise<Page>
  saveRefused(mode: Mode, id: number, target: string): Promise<Task>
  retryRepair(mode: Mode, id: number): Promise<Task>
  publishRepairs(mode: Mode): Promise<Translation>
  scenes(): Promise<string[]>
  context(id: number): Promise<string[]>
  editRow(id: number, target: string, locked: boolean): Promise<Task>
  retranslate(ids: number[], options: Options): Promise<Task>
  publish(): Promise<Translation>
  exportTerms(terms: Term[]): Promise<boolean>
  exportRules(rules: Rule[]): Promise<boolean>
  clearTask(mode: Mode): Promise<void>
  pause(): Promise<void>
  cancel(): Promise<void>
  uninstall(): Promise<void>
  openFolder(): Promise<void>
  launchGame(): Promise<void>
  inspectIntegrity(mode: Mode | null): Promise<Integrity>
  displayPage(ticket: string, page: number): Promise<DisplayCoverage>
  repairDisplays(mode: Mode | null, ticket: string, edits: Record<string, string>, page?: number): Promise<Integrity>
  repairLookups(mode: Mode | null): Promise<Integrity>
  repairVisible(ticket: string): Promise<number>
  fontState(): Promise<FontState>
  inspectFont(path: string): Promise<FontInfo>
  previewFont(font: string): Promise<ArrayBuffer>
  checkFonts(settings: FontSettings): Promise<FontCheck[]>
  applyFonts(settings: FontSettings): Promise<void>
  inspectPackage(path: string): Promise<PackageMetadata>
  previewPackage(path: string): Promise<PackagePreview>
  installPackage(path: string, digest: string, partial: boolean): Promise<void>
  exportPackage(options: PackageOptions): Promise<boolean>
  patchState(): Promise<PatchState>
  restorePatch(id: string): Promise<void>
  deleteBackup(id: string): Promise<void>
  completePatch(): Promise<Task>
}

async function call<T>(name: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(name, args)
  } catch (e) {
    throw new Error(typeof e === 'string' ? e : '无法与桌面服务通信，请重新启动应用。')
  }
}

export const libraryApi: LibraryApi = {
  list: () => call('library_list'),
  cover: path => call('library_cover', { path }),
  remember: (entry, previousPath) => call('library_remember', { entry, previousPath }),
  pin: (path, pinned) => call('library_pin', { path, pinned }),
  remove: path => call('library_remove', { path }),
}

export const bridge: Bridge = {
  getSettings: () => call('get_settings'),
  saveSettings: input => call('save_settings', { input }),
  testConnection: input => call('test_connection', { input }),
  chooseGame: directory => open({
    directory,
    multiple: false,
    title: directory ? '选择游戏文件夹' : '选择游戏启动程序',
    filters: directory ? [] : [{ name: '游戏启动程序', extensions: ['exe'] }],
  }),
  choosePatch: () => open({
    multiple: false, title: '选择 DropLingo 补丁',
    filters: [{ name: 'DropLingo 补丁', extensions: ['dlpatch'] }],
  }),
  chooseFont: () => open({
    multiple: false, title: '选择本地字体',
    filters: [{ name: '字体文件', extensions: ['ttf', 'otf', 'ttc'] }],
  }),
  onDrop: (listener, hover) => getCurrentWebview().onDragDropEvent(({ payload }) => {
    hover(payload.type === 'enter' || payload.type === 'over')
    if (payload.type === 'drop' && payload.paths[0]) listener(payload.paths[0])
  }),
  scan: (path, onProgress) => call('scan', { path, progress: new Channel<ScanProgress>(onProgress) }),
  analyze: force => call('analyze', { force: force ?? false }),
  clearAnalysis: () => call('clear_analysis'),
  getUsage: () => call('get_usage'),
  resetUsage: expected => call('reset_usage', { expected }),
  memories: (offset, limit) => call('memories', { offset, limit }),
  memorySources: mode => call('memory_sources', { mode }),
  memoryPreview: (mode, id) => call('memory_preview', { mode, id }),
  forgetMemory: (mode, id) => call('forget_memory', { mode, id }),
  tasks: () => call('tasks'),
  forecast: (options, resume, includeAnalysis) => call('forecast', { options, resume, includeAnalysis }),
  setPreview: enabled => call('set_preview', { enabled }),
  translate: (onProgress, options, resume, calibration, preview) =>
    call('run_task', { options, resume, ...(preview ? { preview } : {}), ...(calibration ? { calibration } : {}), progress: new Channel<Progress>(onProgress) }),
  prepareExpert: (options, resume, replace = false) => call('prepare_expert', { options, resume, replace }),
  saveOptions: options => call('save_options', { options }),
  rows: query => call('rows', query),
  refusedRows: (mode, offset) => call('refused_rows', { mode, offset }),
  saveRefused: (mode, id, target) => call('save_refused', { mode, id, target }),
  retryRepair: (mode, id) => call('retry_repair', { mode, id }),
  publishRepairs: mode => call('publish_repairs', { mode }),
  scenes: () => call('scenes'),
  context: id => call('context', { id }),
  editRow: (id, target, locked) => call('edit_row', { id, target, locked }),
  retranslate: (ids, options) => call('retranslate', { ids, options }),
  publish: () => call('publish'),
  exportTerms: terms => call('export_terms', { terms }),
  exportRules: rules => call('export_rules', { rules }),
  clearTask: mode => call('clear_task', { mode }),
  pause: () => call('pause'),
  cancel: () => call('cancel'),
  uninstall: () => call('uninstall'),
  openFolder: () => call('open_folder'),
  launchGame: () => call('launch_game'),
  inspectIntegrity: mode => call('inspect_integrity', { mode }),
  displayPage: (ticket, page) => call('display_page', { ticket, page }),
  repairDisplays: (mode, ticket, edits, page = 0) => call('repair_displays', { mode, ticket, edits, page }),
  repairLookups: mode => call('repair_lookups', { mode }),
  repairVisible: ticket => call('repair_visible', { ticket }),
  fontState: () => call('font_state'),
  inspectFont: path => call('inspect_font', { path }),
  previewFont: font => call('preview_font', { font }),
  checkFonts: settings => call('check_fonts', { settings }),
  applyFonts: settings => call('apply_fonts', { settings }),
  inspectPackage: path => call('inspect_package', { path }),
  previewPackage: path => call('preview_package', { path }),
  installPackage: (path, digest, partial) => call('install_package', { path, digest, partial }),
  exportPackage: options => call('export_package', { options }),
  patchState: () => call('patch_state'),
  restorePatch: id => call('restore_patch', { id }),
  deleteBackup: id => call('delete_backup', { id }),
  completePatch: () => call('complete_patch'),
}
