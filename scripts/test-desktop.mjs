// Native smoke test with Windows' actual file picker.
// Use a temporary local profile, game copies and an OpenAI-compatible loopback service.
// For --distributions, first run scripts/test-distributions.py --prepare-only --output target/v03-fixtures.
import assert from 'node:assert/strict'
import { spawn, execFileSync } from 'node:child_process'
import { createServer } from 'node:http'
import { access, copyFile, mkdir, mkdtemp, readdir, readFile, writeFile } from 'node:fs/promises'
import { createRequire } from 'node:module'
import { basename, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { parseArgs } from 'node:util'
import { once } from 'node:events'
import { setTimeout as wait } from 'node:timers/promises'

const root = fileURLToPath(new URL('../', import.meta.url))
const {values: {'upgrade-from': upgrade, studio, displays, distributions, modes, sharing, refusals, gw082, lycoris, calibration, repair, integrity, lookups}, positionals: [executable]} = parseArgs({
  args: process.argv.slice(2), options: {
    'upgrade-from': {type:'string'}, studio: {type:'boolean'}, displays: {type:'boolean'}, lookups: {type:'boolean'}, integrity: {type:'boolean'}, repair: {type:'boolean'}, calibration: {type:'boolean'}, gw082: {type: 'boolean'}, refusals: {type: 'boolean'},
    lycoris: {type: 'boolean'}, sharing: {type: 'boolean'}, distributions: {type: 'boolean'}, modes: {type: 'boolean'},
  }, allowPositionals: true,
})
const exe = resolve(executable ?? join(root, 'apps/desktop/src-tauri/target/release/DropLingo.exe'))
const { chromium } = createRequire(join(root, '.tools/desktop-test/package.json'))('playwright-core')
await access(exe)
if (upgrade) {
  assert.ok(modes, '--upgrade-from requires --modes')
  await access(resolve(upgrade))
}
await mkdir(join(root, 'target'), { recursive: true })
const work = await mkdtemp(join(root, 'target', 'desktop-'))
console.log(work)
// A packaged build runs an isolated engine probe after patch installation.
// Wait for the same completion signal as the integrity test, including on slow disks.
const afterPlayback = {timeout:90000}
const profile = join(work, 'webview')
const games = {}
const titles = {hello: 'Silver Moon Academy', japanese: '夜行列車'}
let translations = {}
for (const [game, dict] of [['hello', 'zh'], ['japanese', 'ja-zh']]) {
  const path = join(work, titles[game])
  const source = distributions
    ? join(root, 'target/v03-fixtures', game, game === 'hello' ? 'archive/game/archive.rpa' : 'compiled/game/script.rpyc')
    : join(root, 'tests/games', game, 'game/script.rpy')
  const script = join(path, 'game', basename(source))
  games[game] = {path, script}
  await mkdir(join(path, 'game'), {recursive: true})
  await copyFile(source, script)
  if (game === 'hello') {
    // Exercise two batches. Only the disposable copy gets the extra lines.
    const extra = Array.from('ABCDEFGHIJKLMNOPQRSTUVWX', c => '    "Extra ' + c + '"')
    await writeFile(join(path, 'game/zz_test.rpy'), 'label extra:\n' + extra.join('\n') + '\n')
  } else if (modes) {
    // Reserve a disposable source file that will get one new line after installation.
    await writeFile(join(path, 'game/zz_update.rpy'), '# Next chapter\n')
  }
  Object.assign(translations, JSON.parse(await readFile(join(root, 'tests/fixtures', dict + '.json'), 'utf8')))
}
let requests = 0
let slowTurn = 0
let studioLimit = 0
const sent = []
let mode = 'normal'
const greeting = 'おかえり、[guest]！'
const tickets = '切符はあと [tickets] 枚。\n乗る？'
const attempts = new Map()
// This is a fixture dictionary, not a Ren'Py parser. Match the handful of
// controls in our sample lines and echo the request-specific marker numbers.
const controls = /\[[a-z]+\]|\{\/?[a-z]+\}|\n/g
const markers = /⟦\d+⟧/g
function reply({id, source, draft}) {
  const tokens = source.match(markers) ?? []
  const original = tokens.length ? Object.keys(translations).find(s =>
    s.replace(controls,'#') === source.replace(markers,'#')) : source
  assert.ok(original, 'unknown masked fixture line ' + source)
  const count = (attempts.get(original) ?? 0) + 1
  attempts.set(original, count)
  if (integrity && original === 'A letter from the coast.' && count === 1) return {id, text: original}
  if (refusals && original === greeting) return {id, refused:true}
  if (repair && ((original === tickets && count === 1) || (original === greeting && mode !== 'manual'))) {
    assert.ok(tokens.length, 'the engine must mask the variables on each attempt')
    return {id, text:'遗漏了占位符'}
  }
  let text = translations[original] ?? '你好'
  if (tokens.length) text = text.replace(controls, () => tokens.shift())
  return {id, text: draft ?? text}
}
const server = createServer(async (req, res) => {
  if (lycoris || gw082) {
    // Private game regressions must stop before consent, even with a mock server.
    requests++
    res.writeHead(403)
    return res.end()
  }
  let data = ''
  for await (const chunk of req) data += chunk
  requests++
  try {
    assert.equal(req.url, '/v1/chat/completions')
    const {messages, model} = JSON.parse(data)
    assert.equal(model, 'drop-test')
    const {items, task, context} = JSON.parse(messages.at(-1).content)
    sent.push({items,task,context})
    if (repair && requests <= 3) {
      res.writeHead(503)
      return res.end('temporary outage')
    }
    if (repair && items.some(item => item.source.startsWith('おかえり、')) && attempts.get(greeting) === 3) await wait(2200)
    if (refusals) {
      assert.ok(messages[0].content.includes('视觉小说') && messages[0].content.includes('性暗示'))
      assert.ok(messages[0].content.includes('"refused":true'))
    }
    if (mode === 'slow' && ++slowTurn >= 2) await wait(2200)
    if (calibration) await wait(380)
    if (studio) {
      const turn = requests
      while (turn > studioLimit && !res.destroyed) await wait(50)
      if (res.destroyed) return
    }
    if (mode === 'unauthorized') {
      res.writeHead(401)
      return res.end('test')
    }
    const content = JSON.stringify(task === 'analyze' ? {
      world:'学院里的故事', terms:[
        {source:'Alice', target:'爱丽丝', kind:'character', alternatives:['艾莉丝','艾丽斯'],note:'说话轻快'},
        {source:'Bob', target:'鲍勃', kind:'character', alternatives:['博布'],note:'语气平和'},
        {source:'Silver Moon Academy', target:'银月学院', kind:'term', alternatives:['银月学园'],note:'学校'}
      ]
    } : {translations: items.map(reply)})
    res.setHeader('Content-Type', 'application/json')
    res.end(JSON.stringify({choices:[{finish_reason:'stop', message:{content}}],
      usage:{prompt_tokens:1000,completion_tokens:90,total_tokens:1090,
        prompt_tokens_details:{cached_tokens:750},prompt_cache_hit_tokens:750,prompt_cache_miss_tokens:250}}))
  } catch (err) {
    console.error(err)
    res.writeHead(400)
    res.end()
  }
})
server.listen(0, '127.0.0.1')
await once(server, 'listening')
const endpoint = 'http://127.0.0.1:' + server.address().port + '/v1'
const env = {...process.env, LOCALAPPDATA:work, APPDATA:work,
  WEBVIEW2_USER_DATA_FOLDER:profile,
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-address=127.0.0.1 --remote-debugging-port=0'}
let app, browser, page
async function launch(dir, binary = exe) {
  browser = undefined
  app = spawn(binary, [], {env: {...env, WEBVIEW2_USER_DATA_FOLDER:dir}, cwd:work, windowsHide:true})
  for (let attempt=0; attempt<160; attempt++) {
    if (app.exitCode !== null) throw new Error('Desktop exited ' + app.exitCode)
    try {
      const [port] = (await readFile(join(dir,'EBWebView','DevToolsActivePort'), 'utf8')).split(/\r?\n/)
      browser = await chromium.connectOverCDP('http://127.0.0.1:' + Number(port), {timeout:2500})
      break
    } catch { await wait(150) }
  }
  assert.ok(browser, 'WebView2 devtools endpoint missing')
  const context = browser.contexts()[0]
  page = context.pages()[0] ?? await context.waitForEvent('page', {timeout:5000})
  page.setDefaultTimeout(15000)
  page.on('pageerror', console.error)
}
try {
  await launch(profile, upgrade ? resolve(upgrade) : exe)
  const button = name => page.getByRole('button', {name, exact: typeof name === 'string'})
  const preflight = () => page.getByRole('dialog', {name:'确认预检提示'})
  const acceptPreflight = async before => {
    await preflight().waitFor()
    assert.equal(requests, before, 'no model requests before preflight consent')
    await preflight().getByRole('button', {name:'继续', exact:true}).click()
  }
  const shot = name => page.screenshot({path: join(work, name + '.png'), scale: 'css', animations:'disabled'})
  const reportShot = async name => {
    const cdp = await page.context().newCDPSession(page)
    try {
      await cdp.send('Emulation.setDeviceMetricsOverride', {width:1100,height:940,deviceScaleFactor:1,mobile:false})
      await wait(220)
      await shot(name)
    } finally {
      await cdp.send('Emulation.clearDeviceMetricsOverride')
      await cdp.detach()
    }
  }
  const smallWindow = async (name, measure) => {
    const cdp = await page.context().newCDPSession(page)
    try {
      await cdp.send('Emulation.setDeviceMetricsOverride', {width:740,height:560,deviceScaleFactor:1,mobile:false})
      await wait(220)
      await shot(name + '-small')
      if (measure) await measure(740,560)
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= 740), 'horizontal window overflow')
    } finally {
      await cdp.send('Emulation.clearDeviceMetricsOverride')
      await cdp.detach()
    }
  }
  const pick = async (path, control, save = false) => {
    const picker = spawn('python', [join(root,'scripts/test-picker.py'), String(app.pid), path, ...(save ? ['--save'] : [])],
      {stdio:'inherit', windowsHide:true})
    const selected = once(picker, 'exit')
    await (control ?? button(path.endsWith('.exe') ? '选择游戏' : '选择文件夹')).click()
    assert.equal((await selected)[0], 0, 'Native file dialog failed')
  }
  await button('选择文件夹').waitFor()
  await page.evaluate(() => document.fonts.ready)
  await shot('home')
  if (studio) {
    // Assemble an unpublished bilingual fixture in the temporary profile. Enough
    // dialogue to keep several real scheduler batches in flight across a pause.
    const path = join(work,'Letters After Rain')
    const dir = join(path,'game')
    await mkdir(join(dir,'gui'),{recursive:true})
    // The built-in artwork is a two-pose sprite sheet. Use one frame for
    // the menu fixture and a single thumbnail for the icon-only game.
    const sheet = await readFile(join(root,'apps/desktop/src/cafe.png'), 'base64')
    const [cover, icon] = await page.evaluate(async data => {
      const src = new Image()
      src.src = 'data:image/png;base64,' + data
      await src.decode()
      const width = src.naturalWidth
      const height = Math.floor(src.naturalHeight / 2) - 2
      function crop(x, y, w, h) {
        const canvas = document.createElement('canvas')
        canvas.width = w
        canvas.height = h
        canvas.getContext('2d').drawImage(src, x,y,w,h, 0,0,w,h)
        return canvas.toDataURL('image/png').split(',')[1]
      }
      return [crop(0,0,width,height), crop(Math.floor(width * .65),height + 4,height,height)]
    }, sheet)
    const menu = join(games.japanese.path,'game/gui')
    await mkdir(menu, {recursive:true})
    await writeFile(join(menu,'main_menu.png'),cover,'base64')
    await writeFile(join(dir,'gui/window_icon.png'),icon,'base64')
    const lines = [
      'define Mia = Character("Mia")', 'define Alex = Character("Alex")', 'label start:',
    ]
    Object.assign(translations, {Mia:'米娅', Alex:'亚历克斯'})
    function say(who, source, target) {
      lines.push('    ' + (who === 'm' ? 'Mia ' : who === 'a' ? 'Alex ' : '') + JSON.stringify(source))
      translations[source] = target
    }
    say('', 'The rain had finally stopped.', '雨终于停了。')
    say('m', 'You are still here?', '你还在这儿？')
    say('a', 'I was waiting for the rain to stop.', '我在等雨停。')
    say('m', 'It stopped ten minutes ago.', '十分钟前就停了。')
    say('a', 'Then I guess I was waiting for you.', '那我想，我是在等你。')
    say('', 'A packet of letters lay under his cup.', '他的杯子底下压着一沓信。')
    say('a', 'Each one has a different return address.', '每封信上的回信地址都不一样。')
    say('m', 'Read them to me in order.', '按顺序念给我听吧。')
    say('m', 'This one was written on a train.', '这封信是在火车上写的。')
    say('a', 'How can you tell?', '你怎么看出来的？')
    say('m', 'Look at the ink.', '看看那些墨迹。')
    say('m', 'The pen slipped at every turn.', '每到一个弯道，笔尖就会滑一下。')
    say('', 'A ticket fell out of the envelope.', '一张车票从信封里掉了出来。')
    say('a', 'A single ticket to the sea.', '一张去海边的单程票。')
    say('m', 'Turn it over.', '翻过来看看。')
    say('a', 'There is a name on the back.', '背面写着一个名字。')
    say('m', 'Do you recognize the handwriting?', '认得这笔迹吗？')
    say('a', 'My mother used to write like that.', '我妈妈以前就这么写字。')
    say('m', 'She left something else for you.', '她还给你留了别的东西。')
    say('', 'Mia opened a battered tin.', '米娅打开了一个旧铁盒。')
    say('a', 'Is that our old camera?', '是我们那台老相机吗？')
    say('m', 'There is still film inside.', '里面还有胶卷。')
    say('a', 'I thought we had lost it.', '我还以为它早就丢了。')
    say('m', 'You can keep it this time.', '这次就交给你保管啦。')
    for (const [place, cn] of [
      ['the harbor','港口'], ['the old town','老城'], ['the lake','湖边'], ['the observatory','天文台'],
      ['the station','车站'], ['the orchard','果园'], ['the bell tower','钟楼'], ['the island','岛上'],
      ['the bakery','面包店'], ['the bridge','桥头'], ['the bookshop','书店'], ['the coast','海边'],
    ]) {
      say('', 'A postcard from ' + place + '.', '一张来自' + cn + '的明信片。')
      say('a', 'Do you remember ' + place + '?', '你还记得' + cn + '吗？')
      say('m', 'I remember the light at ' + place + '.', '我还记得' + cn + '的灯光。')
      say('a', 'We took a photograph at ' + place + '.', '我们在' + cn + '拍过一张照片。')
      say('m', 'There was a cat near ' + place + '.', cn + '附近有只猫。')
      say('a', 'We should visit ' + place + ' again.', '我们该再去一趟' + cn + '。')
    }
    say('', '最後の手紙には、住所がなかった。', '最后一封信上没有地址。')
    say('m', 'これは誰の手紙？', '这是谁的信？')
    say('a', '君に書いたんだ。', '是我写给你的。')
    const script = lines.concat('    return','').join('\n')
    await writeFile(join(dir,'script.rpy'),script)
    await button('设置').click()
    await page.getByLabel('Base URL', {exact:true}).fill(endpoint)
    await page.getByLabel('模型名称', {exact:true}).fill('drop-test')
    await button('保存设置').click()
    await button('保存设置').waitFor({state:'hidden'})
    await pick(games.japanese.path)
    await button('开始汉化').waitFor()
    for (const selector of ['.shelf-open img', '.studio-cover img']) {
      const image = page.locator(selector)
      await image.waitFor()
      assert.ok(await image.evaluate(async img => {
        await img.decode()
        return img.naturalWidth > 0 && img.src.startsWith('data:image/')
      }), 'missing local artwork ' + selector)
    }
    await shot('studio-cover')
    await button('添加游戏').click()
    await pick(path)
    const thumb = button('打开 Letters After Rain').locator('img[data-kind="icon"]')
    await thumb.waitFor()
    await thumb.evaluate(img => img.decode())
    assert.equal(await page.locator('.studio-cover img').count(), 0, 'do not stretch an icon into a banner')
    assert.equal(requests, 0, 'artwork and scanning must be offline')
    const privacy = page.getByRole('switch', {name:'防剧透'})
    const follow = page.getByRole('switch', {name:'跟随最新'})
    const table = page.locator('.live-table')
    const cat = button('三花猫动画')
    assert.ok(await privacy.isChecked())
    await cat.click()
    assert.equal(await cat.getAttribute('aria-pressed'), 'false')
    await cat.click()
    await button('开始汉化').click()
    await preflight().or(page.locator('.live-view')).first().waitFor()
    if (await preflight().isVisible()) await acceptPreflight(0)
    await privacy.waitFor()
    assert.ok(await privacy.isChecked())
    assert.equal(await table.count(), 0)
    await privacy.click()
    await follow.waitFor()
    assert.ok(await follow.isChecked())
    // Hold each response until the browser has finished checking the last one.
    // The first scheduler batch may contain just the two character names.
    const waitForBatch = async n => {
      for (let i=0; i<200 && sent.length < n; ++i) await wait(50)
      assert.ok(sent.length >= n, 'expected fixture batch ' + n)
    }
    studioLimit = 1
    await waitForBatch(2)
    if (sent[0].items.every(i => ['Mia','Alex'].includes(i.source))) {
      studioLimit = 2
      await waitForBatch(3)
    }
    await table.getByText(/[a-z] [a-z]/i).first().waitFor()
    const initial = await table.innerText()
    assert.ok((await table.locator('tbody td:first-child').allTextContents()).some(t => /Mia|Alex|米娅|亚历克斯/.test(t)))
    assert.ok(Object.entries(translations).some(([s,t]) => s.length > 8 && initial.includes(s) && initial.includes(t)))
    const clipped = []
    const measureLayout = async (width, height) => {
      const rect = await page.locator('.studio-foot').boundingBox()
      // Compact mode permits scrolling the workspace, but the inner preview
      // must still track the newest row at every window size.
      if (width >= 980 && (!rect || rect.y < 0 || rect.y + rect.height > height + 1))
        clipped.push({width,height,footer:rect})
      const row = await table.locator('tbody tr').last().boundingBox()
      const viewport = await page.locator('.live-scroll').boundingBox()
      if (!row || !viewport || row.y < viewport.y - 1 || row.y + row.height > viewport.y + viewport.height + 1)
        clipped.push({width,height,lastRow:row,viewport})
      const hiddenEdge = await table.evaluate(el => {
        const edge = el.querySelector('thead th').getBoundingClientRect().bottom
        return [...el.querySelectorAll('tbody tr')].some(tr => {
          const r = tr.getBoundingClientRect()
          return r.top < edge - 1 && r.bottom > edge + 1
        })
      })
      if (hiddenEdge) clipped.push({width,height,partialFirstRow:true})
    }
    const cdp = await page.context().newCDPSession(page)
    try {
      await cdp.send('Emulation.setDeviceMetricsOverride', {width:1440,height:930,deviceScaleFactor:1,mobile:false})
      for (const [theme, label] of [['night','黑夜模式'], ['day','白天模式']]) {
        await button('切换主题').click()
        await page.getByRole('menuitemradio', {name:label}).click()
        await page.locator('html[data-theme=' + theme + ']').waitFor()
        await wait(190)
        await shot('studio-' + theme)
        await measureLayout(1440,930)
      }
      await cdp.send('Emulation.setDeviceMetricsOverride', {width:1180,height:780,deviceScaleFactor:1,mobile:false})
      await wait(190)
      await shot('studio-normal')
      await measureLayout(1180,780)
    } finally {
      await cdp.send('Emulation.clearDeviceMetricsOverride')
      await cdp.detach()
    }
    await smallWindow('studio', measureLayout)
    assert.deepEqual(clipped, [], 'studio footer or translation row clipped after resize')
    await follow.click()
    assert.ok(!await follow.isChecked())
    const frozen = await table.innerText()
    studioLimit += 1
    await waitForBatch(studioLimit + 1)
    assert.equal(await table.innerText(),frozen)
    await follow.click()
    await page.waitForFunction(previous => {
      const text = document.querySelector('.live-table')?.innerText
      return text && text !== previous
    }, frozen)
    await privacy.click()
    assert.ok(await privacy.isChecked())
    assert.equal(await table.count(),0)
    studioLimit += 1
    await waitForBatch(studioLimit + 1)
    const documentText = await page.locator('body').textContent()
    assert.ok(!Object.entries(translations).some(([s,t]) => s.length > 8 && (documentText.includes(s) || documentText.includes(t))))
    await button('暂停任务').click()
    await wait(220)
    const studioLimitBeforePause = studioLimit
    studioLimit = Infinity
    await button('继续汉化').waitFor()
    const patch = join(dir,'zz_droplingo.rpy')
    await assert.rejects(access(patch), {code:'ENOENT'})
    const committed = sent.slice(0,studioLimitBeforePause).flatMap(r => r.items.map(item => item.source))
    const resume = sent.length
    await button('继续汉化').click()
    await button('打开游戏目录').waitFor(afterPlayback)
    assert.ok(sent.length > resume, 'resume should translate remaining lines')
    assert.ok(!sent.slice(resume).some(r => r.items.some(item => committed.includes(item.source))))
    const output = await readFile(patch,'utf8')
    assert.ok(output.includes('雨终于停了。') && output.includes('是我写给你的。'))
    assert.equal(await readFile(join(dir,'script.rpy'),'utf8'),script)
    console.log('PASS native studio artwork, preview privacy, freeze, themes, narrow window, pause and resume')
  } else if (displays) {
    const path = join(work, '高山驿站')
    const dir = join(path, 'game')
    await mkdir(dir, { recursive:true })
    const source = join(dir,'script.rpy')
    const original = 'screen main_menu():\n    textbutton "Start" action Start()\nlabel start:\n    "An old line."\n    return\n'
    await writeFile(source, original)
    const dict=join(work, 'old.json')
    await writeFile(dict, JSON.stringify({Start:'开始旅程','An old line.':'原来的译文。'}))
    execFileSync(join(exe,'../cli/droplingo.exe'),['translate',path,'--dictionary',dict],{env,windowsHide:true})
    const updated = original + 'screen tab_button(txt):\n    text txt.upper()\nscreen tabs():\n    use tab_button("Start")\n    use tab_button("Gallery")\n    text "Room [n]"\n'
    await writeFile(source, updated)
    const patch=join(dir,'zz_droplingo.rpy')
    const before=await readFile(patch,'utf8')
    await pick(path)
    await button(/完整性检查/).click(afterPlayback)
    await button('开始检查').click()
    const panel=page.getByRole('region',{name:'界面文字覆盖'})
    await panel.waitFor(afterPlayback)
    const field=name=>panel.getByRole('textbox',{name:'补译 '+name,exact:true})
    assert.equal(await field('START').inputValue(),'开始旅程')
    assert.equal(await field('GALLERY').inputValue(),'画廊')
    await field('Room [n]').fill('房间')
    await button('补全界面文字').click()
    await button('确认补全 3 条').click()
    await page.getByRole('alert').filter({hasText:'变量'}).waitFor(afterPlayback)
    assert.equal(await field('Room [n]').inputValue(),'房间')
    assert.equal(await readFile(patch,'utf8'),before)
    await field('Room [n]').fill('房间 [n]')
    await button('补全界面文字').click()
    await button('确认补全 3 条').click()
    await panel.getByText(/缺少 0 条/).waitFor(afterPlayback)
    const rendered=await readFile(patch,'utf8')
    for(const t of ['原来的译文。','开始旅程','画廊','房间 [n]']) assert.ok(rendered.includes(t))
    assert.equal(await readFile(source,'utf8'),updated)
    assert.equal(requests,0)
    console.log('PASS native display coverage, local reuse, placeholder repair retry and publication without API calls')
  } else if (lookups) {
    const path = join(work,'林间药铺')
    const dir = join(path, 'game')
    await mkdir(dir, {recursive:true})
    await writeFile(join(dir,'script.rpy'), `init python:
    catalog = {"Herbal tea":{"tip":"Restore 20 health."}}
screen rewards(drops):
    for item in drops:
        $ row = catalog[item]
        textbutton "Details" hovered Show("reward_tip", title=item, description=row["tip"])
screen reward_tip:
    text _("[title]: [description]")
label main_menu:
    call screen main_menu
    return
screen main_menu():
    textbutton "Start" action Start()
screen say(who, what):
    text what id "what"
screen input(prompt):
    vbox:
        text prompt
        input id "input"
label start:
    show text "A letter from the coast."
    pause
    hide text
    $ visitor = renpy.input("Name, please.")
    "Herbal tea"
    "Restore 20 health."
    return
`)
    const dict=join(work,'local.json')
    await writeFile(dict,JSON.stringify({Start:'开始', Details:'查看说明', 'A letter from the coast.':'从海岸来的一封信。',
      'Name, please.':'请输入名字。', 'Herbal tea':'花草茶', 'Restore 20 health.':'恢复 20 点生命值。', '[title]: [description]':'[title]：[description]'}))
    execFileSync(join(exe,'../cli/droplingo.exe'),['translate',path,'--dictionary',dict],{env,windowsHide:true})
    const script = join(dir,'zz_droplingo.rpy')
    const previous=await readFile(script,'utf8')
    await pick(path)
    await button(/完整性检查/).click({timeout:90000})
    await button('开始检查').click()
    const state=page.getByRole('region',{name:'翻译状态分析'})
    await button('自动修复并复测').waitFor({timeout:90000})
    await button('自动修复并复测').click()
    await state.getByRole('button',{name:'取消'}).click()
    assert.equal(await readFile(script,'utf8'),previous)
    await button('自动修复并复测').click()
    assert.match(await state.innerText(),/\[title!t\]：\[description!t\]/)
    await reportShot('lookup-confirm')
    await smallWindow('lookup-confirm')
    await button('确认修复 1 处').click()
    await state.getByText('已修复 1 处').waitFor({timeout:90000})
    await reportShot('lookup-pass')
    const current=await readFile(script,'utf8')
    assert.ok(current.includes('[title!t]：[description!t]'))
    assert.equal(requests,0)
    assert.equal(await button('自动修复并复测').count(),0)
    console.log('PASS offline lookup preview, cancel, repair and recheck, zero API requests')
  } else if (integrity) {
    const path = join(work, '海岸来信')
    const dir = join(path, 'game')
    await mkdir(dir, {recursive: true})
    const intro = 'A letter from the coast.'
    Object.assign(translations, {Start:'开始', [intro]:'一封来自海岸的信。',
      'Name, please.':'请输入名字。','{i}I remember.{/i}':'{i}我还记得。{/i}', 'Farewell.':'再会。'})
    await writeFile(join(dir,'script.rpy'), `label main_menu:
    call screen main_menu
    return
screen main_menu():
    textbutton "Start" action Start()
screen say(who, what):
    text what id "what"
screen input(prompt):
    vbox:
        text prompt
        input id "input"
label start:
    show text "A letter from the coast."
    pause
    hide text
    $ visitor = renpy.input("Name, please.")
    "{i}I remember.{/i}"
    "Farewell."
    return
`)
    await button('设置').click()
    await page.getByLabel('Base URL', {exact:true}).fill(endpoint)
    await page.getByLabel('模型名称', {exact:true}).fill('drop-test')
    await page.getByLabel('API Key', {exact:true}).fill('temporary-test-key')
    await button('保存设置').click()
    await button('保存设置').waitFor({state:'hidden'})
    await pick(path)
    await button('开始汉化').click()
    await acceptPreflight(0)
    await button(/完整性检查/).click({timeout:90000})
    await page.getByText(/可自动补译 1 条/).waitFor()
    await reportShot('integrity')
    await smallWindow('integrity')
    const count = requests
    await button('自动补译并复测').click()
    await reportShot('integrity-confirm')
    assert.equal(requests,count)
    await button('确认补译 1 条').click()
    await page.getByText(/已补译 1 条并重新生成/).waitFor({timeout:90000})
    await page.getByRole('dialog').getByText(/^抽查通过\s*5\s*\/\s*5 条/).waitFor()
    assert.equal(requests,count+1)
    assert.equal(sent.at(-1).items.length,1)
    assert.equal(sent.at(-1).items[0].source,intro)
    const patch = await readFile(join(dir,'zz_droplingo.rpy'),'utf8')
    assert.ok(patch.includes(translations[intro]) && patch.includes(translations['{i}I remember.{/i}']))
    await reportShot('integrity-pass')
    await button('关闭').click()
    await shot('integrity-summary')
    await smallWindow('integrity-summary')
    console.log('PASS local replay, consent, one repair, publication and clean recheck')
  } else if (repair) {
    const {path, script} = games.japanese
    const patch = join(path, 'game', 'zz_droplingo.rpy')
    const original = await readFile(script)
    await button('设置').click()
    await page.getByLabel('Base URL', {exact:true}).fill(endpoint)
    await page.getByLabel('模型名称', {exact:true}).fill('drop-test')
    await page.getByLabel('API Key', {exact:true}).fill('temporary-test-key')
    await button('保存设置').click()
    await button('保存设置').waitFor({state:'hidden'})
    await pick(path)
    await button('开始汉化').click()
    await acceptPreflight(0)
    const countdown = page.getByText(/秒后自动重试/)
    await countdown.waitFor()
    const first = await countdown.innerText()
    await page.waitForFunction(s => !document.body.innerText.includes(s), first)
    assert.equal(requests, 3, 'the open circuit must stop all requests')
    assert.ok(await button('暂停任务').isEnabled())
    await shot('cooldown')
    await smallWindow('cooldown')
    await page.getByText('待补译 1 条', {exact:true}).waitFor({timeout:50000})
    await page.getByRole('heading',{name:/集中补译/}).waitFor()
    await shot('repair-queue')
    await button('打开游戏目录').waitFor(afterPlayback)
    await page.getByText('自动修复 1 条', {exact:true}).waitFor()
    await page.getByText('保留原文 1 条', {exact:true}).waitFor()
    await shot('repair-result')
    await smallWindow('repair-result')
    assert.equal(attempts.get(tickets), 2)
    assert.equal(attempts.get(greeting), 4)
    for (const [line,n] of attempts) {
      if (line !== tickets && line !== greeting) assert.equal(n, 1, 'valid siblings must not be retransmitted')
    }
    const before = await readFile(patch, 'utf8')
    assert.ok(before.includes('还剩 [tickets] 张车票。') && !before.includes('遗漏了占位符'))
    assert.ok(!before.includes('⟦') && !before.includes(translations[greeting]))
    const paid = requests
    await button(/处理异常/).click()
    await page.getByText(/格式未修复/).first().waitFor()
    assert.equal(await page.getByLabel('译文',{exact:true}).inputValue(), greeting)
    await button('AI 补译本条').click()
    await shot('retry-consent')
    await button('取消').click()
    assert.equal(requests, paid, 'opening and cancelling a retry must stay offline')
    mode = 'manual'
    await button('AI 补译本条').click()
    await button('确认补译').click()
    const publish = page.getByRole('dialog').getByRole('button',{name:'重新生成补丁'})
    await publish.waitFor()
    assert.equal(requests, paid + 1)
    assert.equal(attempts.get(greeting), 5)
    assert.equal(sent.at(-1).items.length, 1)
    assert.equal(await readFile(patch,'utf8'), before)
    await publish.click()
    await button('确认生成').click()
    await page.getByText(/已重新生成并安装补丁/).first().waitFor(afterPlayback)
    assert.ok((await readFile(patch,'utf8')).includes(translations[greeting]))
    assert.deepEqual(await readFile(script), original)
    assert.equal(requests, paid + 1)
    console.log('PASS circuit countdown, protected controls, isolated retries, queue, retained source and confirmed repair plus republish')
  } else if (calibration) {
    const path = join(work, '星港来信')
    const dir = join(path, 'game')
    await mkdir(dir, {recursive:true})
    const story = []
    const source = []
    for (const chapter of 'ABCDEFGHIJKL') {
      story.push('label scene_' + chapter + ':')
      for (const line of 'ABCDEFGHIJKLMNOP') {
        const text = 'A letter from sector ' + chapter + ', bearing the mark ' + line + '.'
        source.push(text)
        story.push('    "' + text + '"')
      }
      story.push('    return', '')
    }
    await writeFile(join(dir, 'script.rpy'), story.join('\n'))
    const patch = join(dir,'zz_droplingo.rpy')
    await button('设置').click()
    await page.getByLabel('Base URL', {exact:true}).fill(endpoint)
    await page.getByLabel('模型名称', {exact:true}).fill('drop-test')
    await page.getByLabel('API Key', {exact:true}).fill('temporary-test-key')
    await button('计价与预算').click()
    for (const [label, value] of [['普通输入单价','2'],['缓存输入单价','0.04'],['输出单价','8'],['Token 上限','500000']]) {
      await page.getByLabel(label, {exact:true}).fill(value)
    }
    await button('保存设置').click()
    await button('保存设置').waitFor({state:'hidden'})
    await pick(path)
    await button('估算详情').waitFor()
    await shot('estimate')
    await smallWindow('estimate')
    await button('估算详情').click()
    await page.getByRole('dialog',{name:'翻译估算'}).waitFor()
    await button('关闭').click()
    await button('试译并估算').click()
    await button('取消').click()
    assert.equal(requests,0)
    await button('试译并估算').click()
    await page.getByLabel('试译批次',{exact:true}).fill('3')
    await page.getByLabel('请求上限',{exact:true}).fill('4')
    await shot('limits')
    await button('开始试译').click()
    const result = page.getByRole('dialog',{name:'试译结果'})
    await result.waitFor({timeout:30000})
    assert.ok(requests > 0 && requests <= 3)
    const sampled = sent.flatMap(r => r.items.map(i => i.source))
    assert.ok(sampled.length > 0 && sampled.length < source.length)
    await assert.rejects(access(patch), {code:'ENOENT'})
    await shot('calibrated')
    await button('稍后继续').click()
    await button('继续汉化').click()
    const live = page.getByRole('region',{name:'动态估算'})
    await live.waitFor()
    assert.match(await live.innerText(), /预计剩余/)
    await shot('rolling')
    await smallWindow('rolling')
    await button('打开游戏目录').waitFor(afterPlayback)
    assert.deepEqual(sent.flatMap(r => r.items.map(i => i.source)).sort(), source.sort())
    await access(patch)
    console.log('PASS local forecast, opt-in calibration of', sampled.length, 'rows, live predictions, exact-once resume and install')
  } else if (lycoris || gw082) {
    // Private local fixtures only. Never accept the prompt or launch either game.
    const source = join(root, lycoris ? 'target/lycoris-v088/LycorisRadiata-1.0-pc' : 'target/v082-game/project')
    await access(join(source, 'game/archive.rpa'))
    await pick(lycoris ? join(source, 'LycorisRadiata.exe') : source)
    await button('兼容性详情').waitFor({timeout:120000})
    const report = page.getByRole('dialog', {name:'兼容性详情'})
    const summary = (await page.locator('main').innerText()).replaceAll(',', '')
    if (lycoris) {
      assert.match(summary, /检测到较完整的中文翻译/)
      assert.match(summary, /语言菜单/)
      assert.ok(await button('启动游戏').isEnabled())
      assert.equal(await button('质量').count(), 0)
      assert.equal(await page.getByRole('region',{name:'整作估算'}).count(), 0)
      await shot('lycoris-offer')
      await smallWindow('lycoris-offer')
      await button('查看详情').click()
      assert.match((await report.innerText()).replaceAll(',',''), /提取 1738 处.*去重后 1484 条.*待翻译 1473 条/)
      const evidence = (await report.getByRole('region',{name:'中文识别依据'}).innerText()).replaceAll(',', '')
      assert.match(evidence, /中文翻译 · chinese/)
      assert.match(evidence, /剧情标识匹配 1590 \/ 1590，含汉字的译文 1454 条/)
      assert.match(evidence, /字符串表匹配 97 条，含汉字的译文 84 条/)
      assert.match(evidence, /空译文 0 条 · 原译相同 12 条/)
      assert.match(evidence, /发现语言切换入口 · 中文目录附带字体/)
      await reportShot('lycoris-details')
      await button('关闭').click()
      await button('仍要翻译').click()
      await button('质量').waitFor()
    } else {
      assert.match(summary, /未发现中文翻译/)
      assert.equal(await button('仍要翻译').count(), 0)
    }
    assert.match(summary, /DropLingo 补丁\s*未安装/)
    assert.equal(requests, 0)
    await button('设置').click()
    await page.getByLabel('Base URL', {exact:true}).fill(endpoint)
    await page.getByLabel('模型名称', {exact:true}).fill('drop-test')
    await page.getByLabel('API Key', {exact:true}).fill('temporary-test-key')
    await button('保存设置').click()
    await button('保存设置').waitFor({state:'hidden'})
    await button('质量').click()
    await button('估算详情').waitFor({timeout:120000})
    const estimate = await page.getByRole('region',{name:'整作估算'}).innerText()
    assert.match(estimate,/次请求.*Token/)
    const label = lycoris ? 'lycoris' : 'large'
    await shot(label + '-quality')
    await smallWindow(label + '-quality')
    await button('AI 分析游戏').click()
    await preflight().waitFor()
    const warning = await preflight().innerText()
    assert.ok(warning.includes(endpoint))
    if (lycoris) assert.match(warning, /检测到较完整的中文翻译.*语言菜单.*额外费用/)
    else assert.doesNotMatch(warning, /检测到较完整的中文翻译|检测到部分中文翻译|发现中文资源/)
    await shot(label + '-preflight')
    await smallWindow(label + '-preflight')
    await preflight().getByRole('button',{name:'取消'}).click()
    await preflight().waitFor({state:'hidden'})
    await button('AI 分析游戏').waitFor()
    assert.equal(requests, 0)
    if (!lycoris) {
      await button('兼容性详情').click()
      assert.match((await report.innerText()).replaceAll(',',''), /提取 60913 处.*去重后 46442 条.*待翻译 46429 条/)
      assert.match(await report.innerText(), /已有汉化\s*未发现中文翻译/)
      assert.match(await report.innerText(), /识别 593 处额外显示位置，新增 385 条待译原文。47 处动态表达式/)
      assert.match(await report.innerText(), /检出 6 款需回退的字体，1 处无法静态确认/)
      await button(/查看已排除的 13 个冲突键/).waitFor()
      const state=report.getByRole('region',{name:'翻译状态分析'})
      const counts = (await state.innerText()).replaceAll(',', '')
      assert.match(counts,/无需翻译\s*(\d+)/)
      assert.ok(Number(counts.match(/无需翻译\s*(\d+)/)[1]) >= 64)
      await state.getByRole('button',{name:/查看可能漏译/}).click()
      const risks = state.getByRole('list', {name:'可能漏译依据'})
      assert.match(await risks.innerText(), /MISS/)
      await risks.scrollIntoViewIfNeeded()
      await reportShot('type-risks')
      await state.getByRole('button',{name:/查看无需翻译/}).click()
      const skipped = state.getByRole('list', {name:'无需翻译依据'})
      assert.match(await skipped.innerText(), /数值|整数/)
      await skipped.scrollIntoViewIfNeeded()
      await reportShot('type-counts')
      await state.getByRole('button',{name:/查看分析详情/}).click()
      assert.match(await state.innerText(),/\[name\]: \[description\]/)
      await state.scrollIntoViewIfNeeded()
      await shot('large-translation-state')
      await state.getByRole('button',{name:/收起分析详情/}).click()
      const flow = report.getByRole('region', {name:'动态文本分析'})
      assert.match((await flow.innerText()).replaceAll(',',''),/常规提取 46043 条.*追踪新增 386 条/)
      assert.match(await flow.innerText(),/353 处动态显示位置/)
      assert.match(await flow.innerText(),/已解析 306.*部分解析 12.*未解析 35/s)
      await shot('large-report')
      await flow.getByRole('button',{name:/查看来源示例/}).click()
      const paths = flow.getByRole('list', {name:'动态文本来源示例'})
      assert.equal(await paths.getByRole('listitem').count(),30)
      assert.match(await paths.innerText(),/→/)
      assert.match(await paths.innerText(), /待确认模板.*未标 !t/s)
      await paths.scrollIntoViewIfNeeded()
      await shot('flow-sources')
      await button('关闭').click()
    }
    assert.equal(requests,0)
    console.log('PASS', label, 'offline preflight and cancellation, zero API requests', estimate)
  } else if (refusals) {
    const {path, script} = games.japanese
    const patch = join(path, 'game', 'zz_droplingo.rpy')
    const original = await readFile(script)
    const excluded = '夕暮れの駅に着いた。'
    const table = join(path,'game/tl/None/common.rpym')
    const existing = 'translate None strings:\n    old "' + excluded + '"\n    new "傍晚抵达了车站。"\n'
    await mkdir(join(path,'game/tl/None'), {recursive:true})
    await writeFile(table,existing)
    await button('设置').click()
    await page.getByLabel('Base URL', {exact:true}).fill(endpoint)
    await page.getByLabel('模型名称', {exact:true}).fill('drop-test')
    await page.getByLabel('API Key', {exact:true}).fill('temporary-test-key')
    await button('保存设置').click()
    await button('保存设置').waitFor({state:'hidden'})
    await pick(path)
    assert.equal(await button('兼容性详情').innerText(), '预检有提示')
    const estimate = page.getByRole('region',{name:'整作估算'})
    assert.match(await estimate.innerText(), /次请求.*Token.*未设置单价/s)
    await shot('preflight')
    await smallWindow('preflight')
    await button('兼容性详情').click()
    const report = page.getByRole('dialog', {name:'兼容性详情'})
    assert.match(await report.innerText(), /去重后 10 条.*待翻译 9 条/)
    assert.equal(await report.getByText(excluded,{exact:true}).count(),0)
    await button(/查看已排除的 1 个冲突键/).click()
    await report.getByText(excluded,{exact:true}).waitFor()
    await shot('excluded')
    await button('关闭').click()
    await button('开始汉化').click()
    await preflight().getByText('默认语言表',{exact:true}).waitFor()
    assert.equal(requests,0)
    await shot('preflight-consent')
    await button('取消').click()
    await preflight().waitFor({state:'hidden'})
    assert.equal(requests,0)
    await button('开始汉化').click()
    await acceptPreflight(0)
    await button(/处理拒译/).waitFor(afterPlayback)
    const before = await readFile(patch, 'utf8')
    assert.equal(sent.flatMap(t=>t.items).some(e=>e.source===excluded),false)
    assert.equal(before.includes(excluded),false)
    assert.equal(await readFile(table,'utf8'),existing)
    console.log('PASS offline preflight, cancellation, explicit consent and excluded default keys')
    assert.ok(before.includes('小葵') && before.includes('おかえり、[guest]！'))
    assert.equal(attempts.get(greeting), 1)
    const cost = requests
    await shot('refused')
    await button('汉化其他游戏').click()
    await pick(path)
    await button(/处理拒译/).click()
    const field = page.getByLabel('译文',{exact:true})
    await field.waitFor()
    assert.equal(await field.inputValue(), 'おかえり、[guest]！')
    await shot('repair')
    await smallWindow('repair')
    await field.fill('欢迎回来，[guest]！')
    await button('保存译文').click()
    await button('重新生成补丁').last().waitFor()
    assert.equal(await readFile(patch,'utf8'), before)
    await page.getByRole('dialog').getByRole('button',{name:'重新生成补丁'}).click()
    await button('确认生成').click()
    await page.getByText(/已重新生成并安装补丁/).first().waitFor(afterPlayback)
    assert.ok((await readFile(patch,'utf8')).includes('欢迎回来，[guest]！'))
    assert.deepEqual(await readFile(script), original)
    assert.equal(requests, cost)
    await shot('repaired')
    console.log('PASS structured refusal, rescan, offline correction, explicit republish, no repeated request')
  } else if (sharing) {
    const {path, script} = games.japanese
    const cli = join(exe, '..', 'cli', 'droplingo.exe')
    const patch = join(path, 'game', 'zz_droplingo.rpy')
    const pkg = join(work, 'rail.dlpatch')
    const zip = join(work, 'rail.zip')
    await mkdir(join(path,'renpy'))
    await writeFile(join(path,'renpy','vc_version.py'),"version = '8.6.2.26112614'")
    await writeFile(join(path,'game','options.rpy'),'define config.version = "1.2"\n')
    const original = await readFile(script)
    execFileSync(cli,['translate',path,'--dictionary',join(root,'tests/fixtures/ja-zh.json')],{windowsHide:true})
    await pick(path)
    await button('兼容性详情').click()
    await page.getByText(/Ren’Py 8\.6\.2/).first().waitFor()
    await shot('compatibility')
    await button('关闭').click()
    await button('字体设置').click()
    await page.getByLabel('对白字号比例').press('ArrowRight')
    await button('检查缺字').click()
    await page.getByText('已检查的文字未发现缺字。').waitFor()
    await page.waitForFunction(() => Array.from(document.fonts).some(f => f.family.startsWith('DropLingo') && f.status === 'loaded'))
    await shot('fonts')
    await smallWindow('fonts')
    await button('应用字体').click()
    await page.getByText(/已应用字体/).waitFor()
    assert.match(await readFile(patch,'utf8'),/101/)
    await button('补丁管理').click()
    await button('恢复').first().waitFor()
    await shot('patches')
    await smallWindow('patches')
    for (const file of [pkg,zip]) {
      await button('导出补丁').click()
      await page.getByLabel('作者').fill('星夜汉化组')
      if (file === zip) await page.getByLabel(/独立 ZIP/).check()
      await shot(file === zip ? 'zip' : 'standard')
      await pick(file,button('保存到本机'),true)
      await page.getByText(/已导出/).first().waitFor()
      await access(file)
    }
    await button('恢复').first().click()
    await button('确认恢复').click()
    await page.getByText(/已恢复备份/).waitFor()
    await button('卸载汉化').click()
    await button('确认卸载').click()
    await page.getByText(/汉化补丁已卸载/).first().waitFor()
    await assert.rejects(access(patch))
    if (!await button('选择文件夹').isVisible()) await button(/移除|汉化其他游戏|更换游戏/).first().click()
    await pick(pkg,button('导入补丁'))
    await page.getByText('选择要安装补丁的游戏').waitFor()
    await page.getByText(/夜行列車.*1\.2/).first().waitFor()
    await page.getByText(/星夜汉化组/).first().waitFor()
    await shot('pending')
    // The launcher under test is generated locally and can only create a marker.
    const launcher = join(path,'Train.exe')
    const marker = join(path,'launched.txt')
    execFileSync('rustc', ['--crate-name','test_launch','-o',launcher,'-'], {
      input: '#![windows_subsystem="windows"]\nfn main(){std::fs::write("launched.txt", "ok").unwrap()}',
      cwd: work, windowsHide:true
    })
    await pick(launcher)
    await page.getByText('完全匹配').waitFor()
    await shot('install')
    await button('确认安装').click()
    await page.getByText(/已安装 10 条译文/).first().waitFor()
    assert.ok((await readFile(patch,'utf8')).includes('小葵'))
    assert.deepEqual(original,await readFile(script))
    assert.equal(requests,0)
    await shot('installed')
    await button('补丁管理').click()
    await assert.rejects(access(marker), {code:'ENOENT'})
    await button('启动游戏').click()
    await page.getByText(/已启动游戏/).first().waitFor()
    for (let i=0; i<50 && !await access(marker).then(()=>true,()=>false); i++) await wait(100)
    assert.equal(await readFile(marker,'utf8'),'ok')
    await button('关闭').click()
    await button(/移除|汉化其他游戏|更换游戏/).first().click()
    await writeFile(join(path,'game','extra.rpy'), 'label bonus:\n    "Bonus scene!"\n')
    await pick(path)
    await button('补丁管理').click()
    await pick(pkg,button('导入补丁'))
    const consent = page.getByLabel(/仅安装匹配/)
    await consent.waitFor()
    assert.equal(await button('确认安装').isEnabled(), false)
    await shot('partial')
    await consent.check()
    await button('确认安装').click()
    await page.getByText(/已安装 10 条译文/).first().waitFor()
    const warnOnCompletion = await button('兼容性详情').innerText() === '预检有提示'
    await button('补丁管理').click()
    await button('补译缺失文本').click()
    await page.getByText(/已校验 10 \/ 11 条/).first().waitFor()
    await shot('complete')
    assert.equal(requests,0)
    console.log('PASS user-selected launcher, partial consent and no-key draft with one untranslated line')
    await button('配置 API').click()
    await page.getByLabel('Base URL', {exact:true}).fill(endpoint)
    await page.getByLabel('模型名称', {exact:true}).fill('drop-test')
    await page.getByLabel('API Key', {exact:true}).fill('temporary-test-key')
    await button('保存设置').click()
    await button('重建工作区').click()
    await button('确认重建').click()
    await button('继续翻译').waitFor()
    await page.getByText(/已校验 10 \/ 11 条/).first().waitFor()
    assert.equal(requests,0)
    await button('继续翻译').click()
    if (warnOnCompletion) await acceptPreflight(0)
    await page.getByText(/已校验 11 \/ 11 条/).first().waitFor()
    assert.deepEqual(sent.flatMap(t => t.items.map(i => i.source)),['Bonus scene!'])
    console.log('PASS configured local mock after offline import, sent only the missing line')
    console.log('PASS offline compatibility, real fonts and scale, both export formats, rollback, uninstall and no-key reinstall')
  } else {
  await button('设置').click()
  await page.getByLabel('Base URL', {exact:true}).fill(endpoint)
  await page.getByLabel('模型名称', {exact:true}).fill('drop-test')
  if (!modes) await page.getByLabel('API Key', {exact:true}).fill('temporary-test-key')
  await wait(350)
  await shot('settings')
  await button('计价与预算').click()
  for (const [field, amount] of [['普通输入单价','2'],['缓存输入单价','0.2'],['输出单价','8'],['Token 上限','500000']]) {
    await page.getByLabel(field, {exact:true}).fill(amount)
  }
  await shot('budget')
  await button('计价与预算').click()
  await button('测试连接').click()
  await page.getByText(/连接成功|测试通过|连接正常/).first().waitFor()
  await button('保存设置').click()
  await button('保存设置').waitFor({state:'hidden'})
  assert.equal(requests, 1)
  if (distributions) {
    const busy = join(work, '长篇扫描')
    const folder = join(busy, 'game')
    const launcher = join(busy, '长篇扫描.exe')
    await mkdir(folder, { recursive: true })
    await writeFile(launcher, 'test path only')
    const chapter = await readFile(games.japanese.script)
    for (let i = 0; i < 480; i++) await writeFile(join(folder, i + '.rpyc'), chapter)
    await pick(launcher)
    await page.getByText(/已处理 .+ 个脚本/).waitFor()
    await shot('scan-progress')
    await button('取消扫描').click()
    await page.getByText('已取消扫描。', {exact:true}).waitFor()
    assert.equal(requests, 1, 'cancelled scan must stay offline')
    await assert.rejects(access(join(folder, 'zz_droplingo.rpy')), {code:'ENOENT'})
    await writeFile(join(folder, 'broken.rpa'), 'incomplete archive')
    await pick(launcher)
    await page.getByRole('alert').getByText(/broken\.rpa/).waitFor()
    await shot('broken-archive')
    assert.equal(requests, 1, 'broken archive must stay offline')
    console.log('PASS native scan progress, cancel and broken archive')
  }
  for (const [name, {path, script}] of Object.entries(games)) {
    const patch = join(path, 'game/zz_droplingo.rpy')
    const count = name === 'hello' ? 34 : 10
    const files = (await readdir(join(path, 'game'))).sort()
    const original = await readFile(script)
    const before = requests
    if (name === 'hello') {
      const launcher = join(path, titles.hello + '.exe')
      await writeFile(launcher, 'not an executable')
      await pick(launcher)
    } else {
      await pick(path)
    }
    await page.getByText(titles[name], {exact:true}).first().waitFor()
    await page.getByText(count + ' 条', {exact:true}).waitFor()
    if (distributions) {
      const summary = name === 'hello' ? '1 个 RPA 归档 · 1 个编译脚本' : '1 个编译脚本'
      await page.getByText(summary, {exact:true}).waitFor()
    }
    assert.equal(requests, before, 'scan must remain local')
    await shot(name + '-scan')
    if (modes && name === 'hello') await smallWindow('modes')
    if (name === 'hello') {
      mode = 'slow'
      const start = sent.length
      await button('开始汉化').click()
      await acceptPreflight(before)
      await page.getByText(/已校验 [1-9][0-9]* \/ 34 条/).waitFor()
      await wait(300)
      await shot('progress')
      // One warm-up and up to two independent requests may already be in flight.
      const inFlight = slowTurn
      assert.ok(inFlight === 2 || inFlight === 3)
      await button(modes ? '暂停任务' : '取消任务').click()
      await button('继续汉化').waitFor()
      assert.equal(slowTurn, inFlight, 'stopping must not start another batch')
      await assert.rejects(access(patch), {code:'ENOENT'})
      await shot('resume')
      const completed = sent[start].items.map(i => i.source)
      if (modes) {
        await browser.close()
        if (app.exitCode === null) {
          const stopped = once(app, 'exit')
          app.kill()
          await stopped
        }
        await launch(join(work,'restart-profile'))
        // V1.0 has no shelf. V1.1 remembers the game across webview profiles.
        await page.getByRole('main').first().waitFor()
        if (upgrade || !await page.locator('.studio').count()) await pick(path)
        await button('继续汉化').waitFor()
        if (upgrade) {
          await button('打开 ' + titles.hello).waitFor()
          assert.equal(slowTurn, inFlight)
          console.log('PASS legacy paused task restored and indexed without an automatic request')
        }
      }
      mode = 'normal'
      const retry = sent.length
      const paidBeforeResume = requests
      await button('继续汉化').click()
      if (modes) await acceptPreflight(paidBeforeResume)
      await button('打开游戏目录').waitFor(afterPlayback)
      const replay = sent.slice(retry).flatMap(r => r.items.map(i => i.source))
      assert.equal(replay.length + completed.length, count)
      assert.ok(!completed.some(t => replay.includes(t)), 'a committed batch was sent twice')
    } else {
      await button('开始汉化').click()
      await acceptPreflight(before)
    }
    await button('打开游戏目录').waitFor(afterPlayback)
    await page.getByText('已翻译 ' + count + ' 条', {exact:true}).waitFor()
    const content = await readFile(patch, 'utf8')
    assert.ok(content.includes(name === 'hello' ? '爱丽丝' : '小葵'))
    await page.getByText(/75%/).first().waitFor()
    await shot(name + '-success')
    if (name === 'hello') {
      await button('汉化其他游戏').click()
      await pick(path)
      await button('重新汉化').click()
      const paid = requests
      await page.getByLabel('复用匹配译文（节省调用）',{exact:true}).check()
      await button('确认重新汉化').click()
      await button('打开游戏目录').waitFor(afterPlayback)
      assert.equal(requests,paid,'identical completed game requested paid work again')
      await shot('reuse')
      await button('汉化其他游戏').click()
      await pick(path)
      await button('重新汉化').click()
      await page.getByLabel('复用匹配译文（节省调用）',{exact:true}).uncheck()
      mode = 'unauthorized'
      await button('确认重新汉化').click()
      await page.getByRole('alert').getByText(/401/).waitFor()
      assert.equal(await readFile(patch,'utf8'), content, 'failed update must preserve the last good translation')
      await shot('model-error')
      mode = 'normal'
    } else if (modes) {
      const line = '最終列車はもうすぐ到着します。'
      translations[line] = '末班车快到了。'
      const updatePath = join(path, 'game/zz_update.rpy')
      const update = 'label next_chapter:\n    "' + line + '"\n    return\n'
      await button('汉化其他游戏').click()
      await writeFile(updatePath, update)
      const prior = sent.length
      await pick(path)
      const comparison = page.getByRole('region', {name:'版本对比'})
      await comparison.waitFor()
      assert.match(await comparison.innerText(), /可复用 10 条.*90\.9%/)
      assert.match(await comparison.innerText(), /新增 1/)
      assert.equal(await page.getByRole('radio', {name:/增量翻译/}).isChecked(), true)
      await shot('incremental')
      await smallWindow('incremental')
      await button('重新汉化').click()
      await button('取消').click()
      assert.equal(await readFile(patch, 'utf8'), content)
      assert.equal(sent.length, prior, 'comparison and cancelled confirmation must stay offline')
      await button('重新汉化').click()
      await button('确认增量翻译').click()
      await button('打开游戏目录').waitFor(afterPlayback)
      await page.getByText(/省去 10 条初译.*90\.9%/).waitFor()
      assert.deepEqual(sent.slice(prior).flatMap(r => r.items.map(i => i.source)), [line])
      const updated = await readFile(patch, 'utf8')
      assert.ok(updated.includes('小葵') && updated.includes(translations[line]))
      assert.equal(await readFile(updatePath, 'utf8'), update)
      await button('设置').click()
      await button('翻译记忆').click()
      await button(/删除历史 夜行列車/).waitFor()
      await shot('translation-memory')
      await smallWindow('translation-memory')
      await button(/删除历史 夜行列車/).click()
      await button('确认删除历史').click()
      await page.getByText('已删除该项目的历史译文。').waitFor()
      await button('关闭').click()
      assert.equal(await readFile(patch, 'utf8'), updated)
      console.log('PASS local update preview, cancelled replacement, one new line translated, history cleared')
    }
    await button('卸载汉化').click()
    await button('确认卸载').click()
    await button('确认卸载').waitFor({state:'hidden'})
    await wait(300)
    await assert.rejects(access(patch), {code:'ENOENT'})
    assert.deepEqual(await readFile(script), original)
    assert.deepEqual((await readdir(join(path, 'game'))).sort(), files, 'uninstall must leave only original files')
    if (!await button('选择文件夹').isVisible()) await button(/移除|汉化其他游戏|更换游戏/).first().click()
    console.log('PASS', name)
  }
  if (modes) {
    const {path,script} = games.hello
    const original = await readFile(script)
    const patch = join(path, 'game/zz_droplingo.rpy')
    await pick(path)
    await button('质量').click()
    const before = sent.length
    const paidBeforeAnalysis = requests
    await button('AI 分析游戏').click()
    await acceptPreflight(paidBeforeAnalysis)
    await button('采用全部推荐').click()
    assert.equal(sent[before].task, 'analyze')
    assert.equal(await page.getByText('说话轻快').count(), 0)
    await button('艾莉丝').click()
    await button('轻小说风格').click()
    assert.equal(await page.getByLabel('AI 自动校对',{exact:true}).isChecked(),true)
    const polish=page.getByLabel('AI 全文精校',{exact:true})
    assert.equal(await polish.isChecked(),false)
    await polish.check()
    await wait(250)
    await shot('quality')
    await smallWindow('quality')
    await button('开始汉化').click()
    await button('打开游戏目录').waitFor(afterPlayback)
    const quality = await readFile(patch,'utf8')
    assert.ok(quality.includes('艾莉丝'))
    assert.ok(sent.slice(before).some(r => r.task === 'review' && r.context.issues.length))
    assert.ok(sent.slice(before).some(r => r.task === 'polish' && r.items.every(i=>i.draft)))
    assert.ok(sent.slice(before).some(r => r.context?.style === '轻小说风格'))
    await page.getByText('用量详情', {exact:true}).click()
    await page.getByText(/正文 \+ 校对累计命中率 75%/).waitFor()
    for (const stage of ['分析','正文','校对','精校']) {
      const detail=page.getByRole('group',{name:stage+'累计用量',exact:true})
      await detail.waitFor()
      assert.match(await detail.innerText(),/未命中/)
    }
    await page.getByRole('group',{name:'校对累计用量'}).evaluate(el=>el.scrollIntoView({block:'center'}))
    await shot('stage-usage')
    await smallWindow('stage-usage')
    await page.getByText('用量详情', {exact:true}).click()
    await button('卸载汉化').click()
    await button('确认卸载').click()
    await button('专家').click()
    await button('进入专家工作区').click()
    await page.getByLabel('译文',{exact:true}).fill('阿莉丝')
    await page.getByLabel('锁定译文').check()
    await button('保存译文').click()
    await page.getByText('译文已通过校验并保存。').waitFor()
    await button('剧情记忆').click()
    await page.getByLabel('译文编号',{exact:true}).fill('3')
    await page.getByLabel('新记忆',{exact:true}).fill('爱丽丝和鲍勃在银月学院相遇。')
    await button('添加记忆').click()
    await button('保存配置').click()
    await page.getByText('配置已保存在本地工作区。').waitFor()
    await button('译文').click()
    await button('剧情记忆').click()
    await page.getByLabel('记忆 3',{exact:true}).waitFor()
    assert.equal(await page.getByLabel('记忆 3',{exact:true}).inputValue(), '爱丽丝和鲍勃在银月学院相遇。')
    await shot('memory')
    await smallWindow('memory')
    await button('翻译规则').click()
    await button('添加规则').click()
    await page.getByLabel('阶段 1',{exact:true}).selectOption('post')
    // WebView2 can send the next insertText to the previous field during a resize.
    // Focus each field as a player would and verify it before moving on.
    for (const [label, value] of [['查找 1', '清晨'], ['替换为 1', '早晨'], ['原文包含 1', 'morning']]) {
      const field = page.getByLabel(label, { exact: true })
      await field.click()
      assert.ok(await field.evaluate(el => el === document.activeElement), label)
      await field.fill(value)
      assert.equal(await field.inputValue(), value, label)
    }
    await button('保存配置').click()
    await page.getByText('配置已保存在本地工作区。').waitFor()
    await shot('rules')
    await smallWindow('rules')
    await button('译文').click()
    const expertStart = sent.length
    const paidBeforeExpert = requests
    await button('继续翻译').click()
    await acceptPreflight(paidBeforeExpert)
    await page.getByText(/批量翻译完成/).waitFor()
    assert.ok(!sent.slice(expertStart).some(r => r.items.some(i => i.source === 'Alice')))
    await assert.rejects(access(patch), {code:'ENOENT'})
    await button('质量检查').click()
    await page.getByLabel('筛选状态',{exact:true}).selectOption('corrected')
    await page.getByText('那是一个晴朗的早晨。',{exact:true}).first().waitFor()
    await shot('checks')
    await smallWindow('checks')
    await button('译文').click()
    await page.getByLabel('筛选状态',{exact:true}).selectOption('all')
    await page.getByLabel('选择第 2 条').check()
    await button(/重译选中/).click()
    await page.getByText(/选中条目已重译/).waitFor()
    await shot('expert')
    await smallWindow('expert')
    await button('术语与角色').click()
    const analysisBefore = requests
    await button('AI 分析游戏').click()
    await page.getByText(/新增 3 个建议/).waitFor()
    await page.getByText(/已复用本地分析/).waitFor()
    assert.equal(requests,analysisBefore,'reusing an analysis must not contact the model')
    await shot('glossary')
    await button('重新分析').click()
    await page.getByText(/已完成新分析/).waitFor()
    assert.equal(requests,analysisBefore+1,'a forced refresh must contact the model exactly once')
    assert.equal(sent.at(-1).task,'analyze')
    await button('保存配置').click()
    await button('翻译配置').click()
    const examples = page.getByRole('checkbox',{name:'附带翻译示例'})
    assert.equal(await examples.isChecked(), true)
    await shot('preferences')
    await smallWindow('preferences')
    await examples.uncheck()
    await button('保存配置').click()
    await page.getByText('配置已保存在本地工作区。').waitFor()
    assert.equal(await examples.isChecked(), false)
    await button('译文').click()
    await page.getByText('译名与术语表可能不一致',{exact:true}).first().waitFor()
    await button('生成补丁').click()
    await page.getByText(/还有 1 条译文需要复查/).waitFor()
    await assert.rejects(access(patch), {code:'ENOENT'})
    await wait(250)
    await shot('confirm-review')
    await button('确认生成补丁').click()
    await button('打开游戏目录').waitFor(afterPlayback)
    assert.ok((await readFile(patch,'utf8')).includes('阿莉丝'))
    await button('卸载汉化').click()
    await button('确认卸载').click()
    await page.getByText('汉化补丁已卸载。').waitFor()
    await assert.rejects(access(patch), {code:'ENOENT'})
    assert.deepEqual(await readFile(script), original)
    const callsBeforeRebuild = sent.length
    await button('进入专家工作区').click()
    await button('drop-test').click()
    await button('计价与预算').click()
    await button('删除分析缓存').click()
    await button('确认删除分析缓存').click()
    await page.getByText(/已删除本游戏的分析缓存/).waitFor()
    await button('删除分析缓存').click()
    await button('确认删除分析缓存').click()
    await page.getByText(/本游戏没有分析缓存/).waitFor()
    await button('计价与预算').click()
    await page.getByLabel('模型名称', {exact:true}).fill('another-test-model')
    await button('保存设置').click()
    await button('重建工作区').waitFor()
    assert.equal(await button('全部重译').count(), 0)
    await button('重建工作区').click()
    await button('取消').click()
    await page.getByText(/已校验 34 \/ 34 条/).waitFor()
    await button('重建工作区').click()
    await button('确认重建').click()
    await page.getByText(/已校验 1 \/ 34 条/).waitFor()
    await page.getByText('阿莉丝',{exact:true}).first().waitFor()
    assert.equal(sent.length, callsBeforeRebuild)
    await assert.rejects(access(patch), {code:'ENOENT'})
    console.log('PASS change model, cancel and confirm rebuild, preserve locked edits without requests')
    console.log('PASS process restart, term choices, style, review, locked edits, partial retranslation and manual publication')
  }
  console.log('PASS native WebView2, IPC, mock API, progress, cancel, install and uninstall')
  }
} catch (error) {
  if (page && !page.isClosed()) {
    console.error(await page.locator('body').innerText({timeout:1000}).catch(() => 'No body'))
    await page.screenshot({path:join(work,'error.png')}).catch(() => {})
  }
  throw error
} finally {
  studioLimit = Infinity
  await browser?.close()
  if (app.exitCode === null) app.kill()
  server.close()
}
