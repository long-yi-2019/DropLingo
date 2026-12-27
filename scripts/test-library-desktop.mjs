// Offline WebView2 regression. Run from a D: checkout after scripts/dev-env.ps1.
// node scripts/test-library-desktop.mjs [path/to/DropLingo.exe]
// Requires the same local playwright-core as scripts/test-desktop.mjs.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { access, copyFile, mkdir, mkdtemp, readFile, realpath, rename, rm, writeFile } from 'node:fs/promises'
import { createRequire } from 'node:module'
import { basename, dirname, join, resolve } from 'node:path'
import { setTimeout as wait } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('../', import.meta.url))
assert.match(root, /^D:\\/i, 'Use the project D: drive for all test profiles and artifacts')
const exe = resolve(process.argv[2] ?? join(root, 'apps/desktop/src-tauri/target/release/DropLingo.exe'))
const { chromium } = createRequire(join(root, '.tools/desktop-test/package.json'))('playwright-core')
await access(exe)
const output = join(root, 'target/v11-acceptance')
await mkdir(output, { recursive: true })
assert.equal(await realpath(output), output, 'Refusing redirected test output')
const work = await mkdtemp(join(output, 'profile-'))
const profile = join(work, 'webview')
const env = {
  ...process.env, APPDATA: work, LOCALAPPDATA: work, TEMP: work, TMP: work, TMPDIR: work,
  WEBVIEW2_USER_DATA_FOLDER: profile,
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-address=127.0.0.1 --remote-debugging-port=0 --disable-background-networking',
}
const errors = []
const layoutIssues = []
let app, browser, page, cdp, endpoint
const button = name => page.getByRole('button', { name, exact: true })
const library = () => page.getByRole('complementary', { name: '游戏库' })
const entry = name => button('打开 ' + name)
const manage = name => button('管理 ' + name)

async function launch() {
  app = spawn(exe, [], { cwd: work, env, windowsHide: true })
  await once(app, 'spawn')
  // A restart reuses localStorage, so ignore a stale DevToolsActivePort from the previous instance.
  for (let i = 0; i < 120; i++) {
    if (app.exitCode !== null) throw new Error('Desktop exited ' + app.exitCode)
    try {
      const info = await readFile(join(profile, 'EBWebView', 'DevToolsActivePort'), 'utf8')
      const [port, session] = info.trim().split(/\r?\n/)
      if (session && info !== endpoint && /^\d+$/.test(port)) {
        browser = await chromium.connectOverCDP('http://127.0.0.1:' + port, { timeout: 1500 })
        endpoint = info
        break
      }
    } catch { /* WebView2 is still starting. */ }
    await wait(150)
  }
  assert.ok(browser, 'WebView2 did not publish its local endpoint')
  const context = browser.contexts()[0]
  page = context.pages()[0] ?? await context.waitForEvent('page', { timeout: 5000 })
  page.on('pageerror', error => errors.push(error.message))
  page.setDefaultTimeout(10000)
  cdp = await context.newCDPSession(page)
  await resize(1360, 860)
  await page.waitForFunction(() => Boolean(document.getElementById('root')?.firstElementChild))
  await page.evaluate(() => document.fonts.ready)
  if (await button('展开游戏库').isVisible()) await button('展开游戏库').click()
  assert.equal(await library().count(), 1, 'The game library is missing')
  await library().waitFor()
  assert.match(page.url(), /^https?:\/\/tauri\.localhost\//, 'Expected the bundled desktop application')
}

async function close() {
  await browser?.close()
  browser = undefined
  if (app?.pid && app.exitCode === null) {
    const stopped = once(app, 'exit')
    app.kill()
    await stopped
  }
}

async function resize(width, height) {
  await cdp.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false })
  await page.waitForFunction(([w, h]) => innerWidth === w && innerHeight === h, [width, height])
}

async function shot(name) {
  // A Windows shell picker can clear the original CDP emulation size.
  if (!name.endsWith('-small')) await resize(1360, 860)
  await page.mouse.move(4, 4)
  await page.screenshot({ path: join(output, name + '.png'), scale: 'css', animations: 'disabled' })
  const layout = await page.evaluate(() => {
    const doc = document.documentElement
    const footer = document.querySelector('footer')?.getBoundingClientRect()
    const main = document.querySelector('main')
    return {
      pageX: doc.scrollWidth - doc.clientWidth,
      pageY: doc.scrollHeight - doc.clientHeight,
      mainX: main.scrollWidth - main.clientWidth,
      footerVisible: !!footer && footer.height > 0 && footer.top >= 0 && footer.bottom <= innerHeight + 0.5,
    }
  })
  if (layout.pageX > 0 || layout.pageY > 0 || layout.mainX > 0 || !layout.footerVisible) {
    layoutIssues.push({ name, ...layout })
  }
}

async function pick(path, control) {
  await control.waitFor()
  const picker = spawn('python', [join(root, 'scripts/test-picker.py'), String(app.pid), path],
    { env, stdio: 'inherit', windowsHide: true })
  const selected = once(picker, 'exit')
  await control.click()
  assert.equal((await selected)[0], 0, 'Native folder picker did not accept the test fixture')
  await entry(basename(path)).and(page.locator('[aria-current="true"]')).waitFor()
}

async function add(path) {
  await button('添加游戏').click()
  await pick(path, page.getByRole('dialog', { name: '添加游戏' }).getByRole('button', { name: '选择文件夹' }))
}

async function theme(name, expected) {
  await button('切换主题').click()
  await page.getByRole('menuitemradio', { name, exact: true }).click()
  await checkTheme(expected)
}

async function checkTheme(expected) {
  await page.locator('html[data-theme="' + expected + '"]').waitFor()
  const color = await page.evaluate(() => getComputedStyle(document.body).backgroundColor)
  console.log('Theme', expected, color)
  const [red, green, blue] = color.match(/\d+/g).map(Number)
  const light = (red + green + blue) / 3
  assert.ok(expected === 'day' ? light > 200 : light < 80, 'Theme should change the rendered surface')
}

async function fixture(source, title) {
  const game = join(work, title, 'game')
  await mkdir(join(game, 'saves'), { recursive: true })
  await copyFile(join(root, 'tests/games', source, 'game/script.rpy'), join(game, 'script.rpy'))
  await writeFile(join(game, 'saves/demo.save'), 'offline save', 'utf8')
  return dirname(game)
}

try {
  const english = await fixture('hello', 'Silver Moon Academy')
  const japanese = await fixture('japanese', '夜行列車')
  await launch()
  await checkTheme('night')
  const { version } = JSON.parse(await readFile(join(root, 'apps/desktop/package.json'), 'utf8'))
  assert.equal(await page.locator('.studio-foot span').last().innerText(), 'DropLingo · ' + version)
  await shot('empty-night')
  await add(english)
  await manage(basename(english)).click()
  await button('置顶').click()
  await add(japanese)
  await shot('night')
  await button('搜索游戏').click()
  const search = library().getByRole('searchbox', { name: '搜索游戏' })
  await search.fill('moon')
  await entry(basename(japanese)).waitFor({ state: 'hidden' })
  await entry(basename(english)).waitFor()
  await button('关闭搜索').click()
  await entry(basename(japanese)).waitFor()
  await theme('白天模式', 'day')
  await shot('day')
  await resize(740, 560)
  await button('展开游戏库').waitFor()
  await shot('day-small')
  await button('展开游戏库').click()
  await entry(basename(japanese)).waitFor()
  await shot('library-small')
  await page.keyboard.press('Escape')
  await button('展开游戏库').waitFor()
  await close()
  await launch()
  await checkTheme('day')
  await entry(basename(japanese)).and(page.locator('[aria-current="true"]')).waitFor()
  await entry(basename(english)).waitFor()
  const order = await library().getByRole('button', { name: /^打开 / }).allTextContents()
  assert.equal(order.length, 2)
  assert.match(order[0], /Silver Moon Academy/, 'Pinned game should be listed first after restart')
  await manage(basename(english)).click()
  await button('取消置顶').waitFor()
  const replacement = await fixture('hello', '银月学院')
  await pick(replacement, button('重新定位'))
  await entry(basename(english)).waitFor({ state: 'hidden' })
  await close()

  // Only move this test's generated folder, never a directory supplied by a user.
  const moved = join(work, '银月学院 2')
  assert.equal(await realpath(work), work)
  assert.equal(await realpath(replacement), replacement)
  assert.equal(dirname(replacement), work)
  assert.equal(dirname(moved), work)
  await rename(replacement, moved)
  await launch()
  await entry(basename(replacement)).getByText('路径失效').waitFor()
  await entry(basename(replacement)).click()
  await pick(moved, button('重新定位'))
  await entry(basename(replacement)).waitFor({ state: 'hidden' })
  await manage(basename(moved)).click()
  await button('取消置顶').waitFor()
  await button('从游戏库移除').click()
  await button('确认移除').click()
  await entry(basename(moved)).waitFor({ state: 'hidden' })
  await entry(basename(japanese)).waitFor()
  for (const dir of [english, moved]) {
    assert.deepEqual(await readFile(join(dir, 'game/script.rpy')), await readFile(join(root, 'tests/games/hello/game/script.rpy')))
    assert.equal(await readFile(join(dir, 'game/saves/demo.save'), 'utf8'), 'offline save')
  }
  await theme('黑夜模式', 'night')
  await page.emulateMedia({ colorScheme: 'light' })
  await theme('跟随系统', 'day')
  await page.emulateMedia({ colorScheme: 'dark' })
  await checkTheme('night')
  assert.deepEqual(errors, [], 'Unexpected WebView2 exceptions')
  assert.deepEqual(layoutIssues, [], 'Page, translation workspace or footer outside the viewport')
  console.log('PASS library, pin, search, restart, relocate/missing path, remove, intact script and save, themes and layout')
  console.log('Screenshots:', output)
} catch (error) {
  if (page && !page.isClosed()) {
    console.error(await page.locator('body').innerText({ timeout: 1000 }).catch(() => 'No body'))
    await page.screenshot({ path: join(output, 'error.png') }).catch(() => {})
  }
  throw error
} finally {
  await close()
  const owned = await realpath(work)
  assert.ok(owned === work && dirname(owned) === output && /^profile-\w{6}$/.test(basename(owned)))
  await rm(owned, { recursive: true, maxRetries: 15, retryDelay: 100 })
}
