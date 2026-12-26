import { describe, expect, it } from 'vitest'
import common from '../../../src-tauri/src/core/web.js?raw'
import english from '../../../src-tauri/src/i18n/en.rs?raw'
import portuguese from '../../../src-tauri/src/i18n/pt_br.rs?raw'
import page from '../../../src-tauri/src/modules/ai/share.html?raw'
import { UNITS } from '@/i18n/fill'

/** Only what the page uses of an element. */
class Part {
  tagName = ''
  children: Part[] = []
  parent: Part | null = null
  textContent = ''
  value = ''
  className = ''
  content = ''
  hidden = false
  disabled = false
  dataset: Record<string, string> = {}
  style: Record<string, string> = {}
  scrollTop = 0
  scrollHeight = 0
  clientHeight = 0
  #on: Record<string, (e: object) => void> = {}

  get lastChild(): Part | null {
    return this.children.at(-1) ?? null
  }
  append(...all: (Part | string)[]) {
    for (const x of all) {
      const e = typeof x === 'string' ? Object.assign(new Part(), { textContent: x }) : x
      e.parent = this
      this.children.push(e)
    }
  }
  remove() {
    if (this.parent) this.parent.children = this.parent.children.filter((c) => c !== this)
  }
  replaceChildren() {
    this.children = []
  }
  setAttribute() {}
  focus() {}
  querySelector() {
    return new Part()
  }
  addEventListener(name: string, run: (e: object) => void) {
    this.#on[name] = run
  }
  fire(name: string) {
    this.#on[name]?.({ preventDefault() {} })
  }
}

const settle = () => new Promise((r) => setTimeout(r, 10))

/** The chat of the phone, with a server that writes what the test tells it to. Without texts, each one is its key. */
async function phone(texts: Record<string, string> = {}) {
  const parts: Record<string, Part> = {}
  const $ = (id: string) => (parts[id] ??= new Part())
  const document = {
    hidden: true,
    documentElement: new Part(),
    getElementById: $,
    createElement: (tag: string) => Object.assign(new Part(), { tagName: tag.toUpperCase() }),
    querySelector: () => new Part(),
    querySelectorAll: () => [],
    addEventListener() {},
  }
  /** What the server received in each question. */
  const asked: { role: string; content: string }[][] = []
  let to: ReadableStreamDefaultController<Uint8Array>
  const fetch = async (path: string, init: RequestInit) => {
    if (path === '/state') return Response.json({ ready: true, model: 'Qwen' })
    asked.push(JSON.parse(String(init.body)))
    const words = new ReadableStream<Uint8Array>({ start: (c) => void (to = c) })
    init.signal!.addEventListener('abort', () => to.error(init.signal!.reason))
    return new Response(words)
  }
  const words = { lang: 'en', units: UNITS, t: new Proxy(texts, { get: (_, key) => texts[String(key)] ?? String(key) }) }
  const script = /<script>([\s\S]*)<\/script>/.exec(page)![1]!.replace('/* SCRIPT */', common)
  new Function('WORDS', 'document', 'location', 'fetch', 'requestAnimationFrame', 'cancelAnimationFrame', script)(words, document, { hash: '#code' }, fetch, (f: () => void) => setTimeout(f), clearTimeout)
  await settle()
  return {
    asked,
    list: $('list'),
    box: $('text'),
    name: $('name'),
    async say(line: object) {
      to.enqueue(new TextEncoder().encode(JSON.stringify(line) + '\n'))
      await settle()
    },
    async end() {
      to.close()
      await settle()
    },
    async ask(text: string) {
      $('text').value = text
      $('form').fire('submit')
      await settle()
    },
    async fresh() {
      $('new').fire('click')
      await settle()
    },
  }
}

describe('chat of the phone', () => {
  it('sends the whole conversation', async () => {
    const p = await phone()
    await p.ask('first')
    await p.say({ text: 'answer' })
    await p.end()
    await p.ask('second')
    expect(p.asked).toEqual([
      [{ role: 'user', content: 'first' }],
      [
        { role: 'user', content: 'first' },
        { role: 'assistant', content: 'answer' },
        { role: 'user', content: 'second' },
      ],
    ])
  })

  it('says the whole name of the model before the first question', async () => {
    expect((await phone()).name.textContent).toBe('Qwen')
  })

  it('writes the next line of an item without the spaces that the model put before it', async () => {
    const p = await phone()
    await p.ask('how?')
    await p.say({ text: '1. Open the curve.\n   It keeps the clock.\n2. Test it.' })
    await p.end()
    const [list, ...rest] = p.list.children[1]!.children[0]!.children
    expect(list!.children.map((item) => item.children.map((x) => x.textContent).join(''))).toEqual(['Open the curve.\nIt keeps the clock.', 'Test it.'])
    expect([list!.tagName, rest]).toEqual(['OL', []])
  })

  it('keeps a number and its unit in the same line, except in code and in what goes back to the model', async () => {
    const p = await phone()
    await p.ask('how?')
    await p.say({ text: 'Try 850 mV, **not 900 mV**, with `sleep 5 s`.' })
    await p.end()
    const [text] = p.list.children[1]!.children[0]!.children
    expect(text!.children.map((x) => x.textContent)).toEqual(['Try 850\u00a0mV, ', 'not 900\u00a0mV', ', with ', 'sleep 5 s', '.'])
    await p.ask('and then?')
    expect(p.asked[1]![1]!.content).toBe('Try 850 mV, **not 900 mV**, with `sleep 5 s`.')
  })

  it.each([
    ['English', english],
    ['Portuguese', portuguese],
  ])('counts the tokens of an answer in %s', async (_, rust) => {
    const p = await phone({ chat_numbers: /chat_numbers.* = "(.*)";/.exec(rust)![1]! })
    const numbers = async (tokens: number) => {
      await p.ask('how?')
      await p.say({ text: 'So.' })
      await p.say({ stats: { speed: 40, first: 900, tokens, end: 'stop' } })
      await p.end()
      return p.list.children.at(-1)!.children.at(-1)!.textContent
    }
    expect([await numbers(1), await numbers(2)]).toEqual([expect.stringMatching(/· 1 token$/), expect.stringMatching(/· 2 tokens$/)])
  })

  it('starts a new conversation while the model still reads the question', async () => {
    const p = await phone()
    await p.ask('first')
    await p.fresh()
    expect([p.list.children, p.box.value]).toEqual([[], ''])
    await p.ask('second')
    expect(p.asked[1]).toEqual([{ role: 'user', content: 'second' }])
  })

  it('starts a new conversation without the answer that was being written', async () => {
    const p = await phone()
    await p.ask('first')
    await p.say({ text: 'half of an ans' })
    await p.fresh()
    await p.ask('second')
    expect(p.asked[1]).toEqual([{ role: 'user', content: 'second' }])
  })

  it('gives the question back when the answer stops before the first word', async () => {
    const p = await phone()
    await p.ask('first')
    await p.ask('')
    expect([p.list.children, p.box.value]).toEqual([[], 'first'])
  })
})
