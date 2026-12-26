// A headless Chrome or Edge with a profile of its own, driven over the DevTools protocol, without any package.
import { spawn } from 'node:child_process'
import { existsSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const CHROME = [process.env.CHROME, '/usr/bin/google-chrome', '/usr/bin/chromium', 'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe', 'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe'].find((p) => p && existsSync(p))

/** `scale` = the one of the screen in Windows: 1.25 for 125%. A page can pretend one too, but then a canvas doesn't know its real pixels. */
export async function launch(scale = 1) {
  if (!CHROME) throw new Error('Chrome or Edge is needed. Set CHROME with the path of the program.')
  const profile = mkdtempSync(join(tmpdir(), 'alkaline-audit-'))
  const chrome = spawn(CHROME, ['--headless=new', '--no-sandbox', '--disable-gpu', '--disable-background-timer-throttling', '--disable-backgrounding-occluded-windows', '--disable-renderer-backgrounding', `--force-device-scale-factor=${scale}`, '--remote-debugging-port=0', `--user-data-dir=${profile}`, 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] })
  const address = await new Promise((ok, fail) => {
    let said = ''
    chrome.stderr.on('data', (d) => {
      said += d
      const m = said.match(/DevTools listening on (ws:\S+)/)
      if (m) ok(m[1])
    })
    chrome.on('exit', () => fail(new Error(said.slice(-800))))
  })
  const socket = new WebSocket(address)
  await new Promise((ok, fail) => Object.assign(socket, { onopen: ok, onerror: fail }))
  let ids = 0
  const waiting = new Map()
  const listeners = new Map()
  socket.onmessage = (m) => {
    const d = JSON.parse(m.data)
    if (d.id) {
      waiting.get(d.id)?.(d)
      waiting.delete(d.id)
    } else listeners.get(d.sessionId)?.(d)
  }
  const send = (method, params = {}, sessionId) =>
    new Promise((ok, fail) => {
      const id = ++ids
      waiting.set(id, (d) => (d.error ? fail(new Error(`${method}: ${d.error.message}`)) : ok(d.result)))
      socket.send(JSON.stringify({ id, method, params, sessionId }))
    })

  /** A window of its own, with nothing saved from the others. `before` runs ahead of the page; its errors go to `problems`. */
  async function open(url, before, problems) {
    const { browserContextId } = await send('Target.createBrowserContext')
    const { targetId } = await send('Target.createTarget', { url: 'about:blank', browserContextId })
    const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true })
    const cdp = (method, params) => send(method, params, sessionId)
    let heap = ''
    listeners.set(sessionId, (d) => {
      if (d.method === 'HeapProfiler.addHeapSnapshotChunk') heap += d.params.chunk
      if (d.method === 'Runtime.exceptionThrown') problems.push(d.params.exceptionDetails.exception?.description ?? d.params.exceptionDetails.text)
      if (d.method === 'Runtime.consoleAPICalled' && d.params.type === 'error') problems.push(d.params.args.map((a) => a.value ?? a.description).join(' '))
    })
    await cdp('Runtime.enable')
    await cdp('Page.enable')
    await cdp('Page.addScriptToEvaluateOnNewDocument', { source: before })
    await cdp('Page.navigate', { url })
    return {
      cdp,
      async run(fn, ...args) {
        const r = await cdp('Runtime.evaluate', { expression: `(${fn})(...${JSON.stringify(args)})`, awaitPromise: true, returnByValue: true })
        if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text)
        return r.result.value
      },
      size: (width, height) => cdp('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 0, mobile: false }),
      /** A phone: `notch` = what the camera and the bar of the system cover, above and below. */
      async phone(width, height, notch) {
        await cdp('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 2, mobile: true })
        await cdp('Emulation.setSafeAreaInsetsOverride', { insets: { top: notch[0], bottom: notch[1] } })
      },
      async key(key, code, modifiers = 0) {
        const windowsVirtualKeyCode = key.length === 1 ? key.toUpperCase().charCodeAt(0) : { Tab: 9, Enter: 13, Escape: 27, ArrowUp: 38, ArrowDown: 40 }[key]
        for (const type of ['keyDown', 'keyUp']) await cdp('Input.dispatchKeyEvent', { type, key, code, modifiers, windowsVirtualKeyCode, ...(key === 'Enter' && type === 'keyDown' && { text: '\r' }) })
      },
      /** The real mouse, which also moves the focus: `mouseMoved`, `mousePressed` or `mouseReleased`. */
      mouse: (type, x, y) => cdp('Input.dispatchMouseEvent', { type, x, y, button: type === 'mouseMoved' ? 'none' : 'left', clickCount: 1 }),
      /** What the browser itself keeps for the page, which the memory of JavaScript doesn't show: how many objects of each kind. */
      async kept() {
        heap = ''
        await cdp('HeapProfiler.takeHeapSnapshot', { reportProgress: false })
        const { snapshot, nodes, strings } = JSON.parse(heap)
        heap = ''
        const fields = snapshot.meta.node_fields
        const [type, name] = ['type', 'name'].map((f) => fields.indexOf(f))
        const native = snapshot.meta.node_types[type].indexOf('native')
        const kinds = new Map()
        for (let i = 0; i < nodes.length; i += fields.length) if (nodes[i + type] === native) kinds.set(strings[nodes[i + name]], (kinds.get(strings[nodes[i + name]]) ?? 0) + 1)
        return kinds
      },
      async shot(file) {
        const { data } = await cdp('Page.captureScreenshot', { format: 'png' })
        writeFileSync(file, Buffer.from(data, 'base64'))
      },
      async close() {
        listeners.delete(sessionId)
        await send('Target.disposeBrowserContext', { browserContextId })
      },
    }
  }

  return {
    open,
    async close() {
      // Closed by itself, it also ends its other processes, which would still write in the profile.
      const gone = new Promise((r) => chrome.once('exit', r))
      await send('Browser.close').catch(() => chrome.kill())
      await gone
      socket.close()
      try {
        rmSync(profile, { recursive: true, force: true, maxRetries: 10 })
      } catch {
        console.warn(`A profile of the browser stayed in ${profile}`)
      }
    },
  }
}
