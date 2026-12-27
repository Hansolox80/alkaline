// The rules of the visual audit. `measure` runs inside the page: it reads the real boxes on the screen and returns what is
// out of place, one line for each problem. It knows nothing about the screens, so a new one is covered from the start.
// `window.__KEYS__` has the keys of the dictionaries. `data-raw` marks literal text, such as the name of a registry value.

export function measure(part) {
  const problems = []
  const sizes = {}
  const root = part ?? document.querySelector('dialog[open]') ?? document.body
  const main = document.querySelector('main')
  // A link can open a screen in the middle. Everything is measured from the top.
  if (main) main.scrollTop = 0

  const styles = new Map()
  const css = (el) => styles.get(el) ?? styles.set(el, getComputedStyle(el)).get(el)
  const boxes = new Map()
  const box = (el) => boxes.get(el) ?? boxes.set(el, el.getBoundingClientRect()).get(el)
  // A text only for screen readers has a box, and nothing of it on the screen.
  const seen = (el) => el.checkVisibility({ opacityProperty: true, visibilityProperty: true }) && css(el).clipPath !== 'inset(50%)'
  const px = (v) => Math.round(v * 10) / 10
  const short = (s) => (s.length > 70 ? `${s.slice(0, 70)}…` : s)
  const words = (el) => short((el.innerText || el.value || el.getAttribute('aria-label') || '').replace(/\s+/g, ' ').trim())
  const name = (el) => `${el.tagName.toLowerCase()}${el.getAttribute('role') ? `[${el.getAttribute('role')}]` : ''} "${words(el)}"`
  const report = (rule, text) => problems.push({ rule, text })

  /* The part of the window where the contents of an element can appear. `main` scrolls: what is below it also counts. */
  const clips = new Map()
  const clip = (el) => {
    if (!el || el === document.documentElement) return { left: 0, right: innerWidth, top: -1e6, bottom: 1e6 }
    const known = clips.get(el)
    if (known) return known
    const s = css(el)
    const area = { ...clip(s.position === 'fixed' ? null : el.parentElement) }
    const r = box(el)
    if (s.overflowX !== 'visible') {
      area.left = Math.max(area.left, r.left)
      area.right = Math.min(area.right, r.right)
    }
    // What is below the window also counts, unless something else of the page is there.
    if (s.overflowY !== 'visible' && !(el === main && r.bottom >= innerHeight - 1) && el !== document.body) {
      area.top = Math.max(area.top, r.top)
      area.bottom = Math.min(area.bottom, r.bottom)
    }
    clips.set(el, area)
    return area
  }
  const meet = (a, b) => ({ left: Math.max(a.left, b.left), right: Math.min(a.right, b.right), top: Math.max(a.top, b.top), bottom: Math.min(a.bottom, b.bottom) })
  const empty = (r) => r.right - r.left < 1 || r.bottom - r.top < 1
  const middle = (r) => (r.top + r.bottom) / 2
  /** In the same line. */
  const level = (a, b) => Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > 0.5 * Math.min(a.bottom - a.top, b.bottom - b.top)
  const sideBySide = (a, b) => level(a, b) && (a.right <= b.left + 1 || b.right <= a.left + 1)

  const everything = [...root.querySelectorAll('*')].filter((el) => !el.closest('svg') || el.matches('svg'))
  const elements = everything.filter(seen)

  /* ── Texts ── */
  const texts = []
  const nodes = []
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT)
  for (let node; (node = walker.nextNode()); ) {
    const text = node.data.replace(/\s+/g, ' ').trim()
    const el = node.parentElement
    if (!text || el.closest('option, script, style, title, .sr-only') || !seen(el)) continue
    nodes.push(node)
    const r = document.createRange()
    r.selectNodeContents(node)
    // 0. A number away from its unit.
    if (/^[~≈<>≤≥+−-]?\s?(\S{1,2}\s?)?[\d.,:]+\s\S{1,5}$/.test(text) && r.getBoundingClientRect().height > parseFloat(css(el).fontSize) * 2.2) report('value in two lines', `"${text}"`)
    for (const line of r.getClientRects()) {
      if (line.width < 1) continue
      const visible = meet(line, clip(el))
      // The space that a text itself brings is already in its box.
      texts.push({ el, text, line, visible, hidden: empty(visible), spaced: /^\s|\s$/.test(node.data) && css(el).whiteSpace.startsWith('pre') })
    }
  }

  // Inside a sentence too: no line ends with the number and leaves the unit to the next one.
  const UNIT = /(\d) (?=(?:[KMGTP]?i?B|[KMG]b)(?:\/s)?\b|[KMG]T\/s|[kMG]?Hz\b|[mk]?Wh?\b|m?V\b|m?A\b|°|µs\b|ms\b|min\b|FPS\b|RPM\b|tok\/s)|([≈~]) (?=\d)/g
  const letter = document.createRange()
  const topOf = (node, i) => {
    letter.setStart(node, i)
    letter.setEnd(node, i + 1)
    return letter.getBoundingClientRect().top
  }
  for (const node of nodes)
    for (const m of node.data.matchAll(UNIT)) {
      const at = m.index + 1
      if (topOf(node, at + 1) - topOf(node, at - 1) > 6) report('unit in the next line', `"${short(node.data.slice(Math.max(0, m.index - 12), at + 12).replace(/\s+/g, ' '))}"`)
    }

  // And no sentence leaves its last word alone in a line.
  for (const node of nodes) {
    const el = node.parentElement
    const text = node.data.replace(/\s+$/, '')
    const from = text.lastIndexOf(' ') + 1
    if (el.lastChild !== node || text.split(' ').length < 6 || text.length - from > 12 || box(el).width < 200 || /^inline/.test(css(el).display) || el.closest('pre, .font-mono')) continue
    if (topOf(node, from) - topOf(node, from - 2) > 6) report('last word alone', `"…${text.slice(-40)}"`)
  }

  // 45. An option of a command (`-ngl`) stays with its hyphen: alone at the end of a line, it reads as another command.
  for (const node of nodes) {
    if (!node.parentElement.closest('pre, code, .font-mono')) continue
    for (const m of node.data.matchAll(/(?<=^|\s)--?(?=\w)/g)) {
      const at = m.index + m[0].length
      if (topOf(node, at) - topOf(node, at - 1) > 6) report('option parted from its hyphen', `"${short(node.data.slice(Math.max(0, m.index - 20), at + 20).replace(/\s+/g, ' '))}"`)
    }
  }

  const clear = (color) => color === 'transparent' || /[,/]\s*0\)$/.test(color)
  const surfaces = new Map()
  const isSurface = (el) => {
    const known = surfaces.get(el)
    if (known !== undefined) return known
    const s = css(el)
    const bordered = parseFloat(s.borderTopWidth) > 0 && parseFloat(s.borderLeftWidth) > 0 && !clear(s.borderTopColor)
    const filled = !clear(s.backgroundColor) || s.backgroundImage.startsWith('linear-gradient')
    const yes = (bordered || filled) && s.display !== 'inline' && el !== document.body
    surfaces.set(el, yes)
    return yes
  }
  const surfaceOf = (el) => {
    for (let e = el; e && e !== document.body; e = e.parentElement) if (isSurface(e)) return e
    return null
  }

  for (const t of texts) {
    if (t.hidden) continue
    // 1. A text that leaves the box around it, or that touches its border.
    const around = surfaceOf(t.el)
    if (around) {
      const r = box(around)
      const bordered = parseFloat(css(around).borderLeftWidth) > 0
      const room = bordered && r.width > 40 ? 2 : -1
      if (t.visible.left < r.left + room || t.visible.right > r.right - room) report('text outside its box', `"${short(t.text)}" ${px(t.visible.left)}–${px(t.visible.right)} in ${name(around)} ${px(r.left)}–${px(r.right)}`)
      if (t.visible.top < r.top - 2 || t.visible.bottom > r.bottom + 2) report('text outside its box', `"${short(t.text)}" is taller than ${name(around)}: ${px(t.visible.top)}–${px(t.visible.bottom)} in ${px(r.top)}–${px(r.bottom)}`)
    }
  }

  // 2. Texts cut without a way to read them. The tooltip shows all of a `.truncate` text and of anything with `data-tip`.
  const told = (el) => el.closest('[data-tip], [title], .truncate, [data-scroll], textarea, pre, select')
  for (const el of elements) {
    const s = css(el)
    if (el.matches('svg, input, textarea, select, canvas, img') || el.closest('.sr-only')) continue
    const wide = el.scrollWidth - el.clientWidth
    const tall = el.scrollHeight - el.clientHeight
    if (wide > 1 && el.clientWidth > 0) {
      if (s.overflowX === 'auto' || s.overflowX === 'scroll') {
        if (!el.closest('[data-scroll], pre')) report('horizontal scroll', `${name(el)} has ${wide} px more than it shows`)
      } else if (s.overflowX !== 'visible' && el.innerText?.trim() && !told(el) && texts.some((t) => el.contains(t.el) && t.line.right > box(el).right + 1 && !told(t.el))) report('text cut without a tooltip', name(el))
    }
    if (tall > 2 && el.clientHeight > 0 && s.overflowY !== 'visible') {
      if (s.overflowY === 'hidden' || s.overflowY === 'clip') {
        if (el.innerText?.trim() && !told(el) && texts.some((t) => el.contains(t.el) && t.line.bottom > box(el).bottom + 3 && !told(t.el))) report('text cut without a tooltip', `${name(el)}: ${tall} px below`)
      } else if (tall < 8 && el !== main) report('scrolls for a few pixels', `${name(el)}: ${tall} px`)
    }
  }
  // A sentence that ends in the middle looks whole: only the "…" says that there is more. A row of flex items never draws it.
  for (const el of elements) {
    const s = css(el)
    if (s.overflowX !== 'hidden' && s.overflowX !== 'clip') continue
    const across = s.textOverflow === 'ellipsis' && !/flex|grid/.test(s.display)
    const down = s.webkitLineClamp !== 'none'
    const cut = texts.find((t) => {
      if (!el.contains(t.el) || t.el.closest('[data-scroll]')) return false
      // Under another box that cuts first, this one has nothing to say.
      const right = t.line.right > box(el).right + 1 && Math.abs(t.visible.right - box(el).right) < 1
      const below = t.line.bottom > box(el).bottom + 3 && t.line.top < box(el).bottom - 3 && Math.abs(t.visible.bottom - box(el).bottom) < 1
      return (right && !across) || (below && !down)
    })
    if (cut) report('cut without "…"', `"${short(cut.text)}" in ${name(el)}`)
  }
  // A name cut so short that it says nothing, or that looks like another one of the same list. A path and a command are
  // known by their beginning, and a sentence by its first words.
  const brief = elements.filter((el) => el.matches('.truncate') && el.clientWidth > 0 && el.scrollWidth > el.clientWidth + 1 && el.innerText.length < 50 && !/[\\/]|--/.test(el.innerText))
  const kept = (el) => {
    const text = el.innerText.trim()
    return text.slice(0, Math.max(0, Math.floor((text.length * el.clientWidth) / el.scrollWidth) - 1))
  }
  brief.forEach((el, i) => {
    const part = el.clientWidth / el.scrollWidth
    if (part < 0.4 || (part < 0.6 && kept(el).length < 12)) report('cut too short', `${name(el)}: ${el.clientWidth} px of ${el.scrollWidth}`)
    const all = el.closest('tbody, ul, ol')
    const twin = all && brief.slice(i + 1).find((b) => all.contains(b) && b.className === el.className && b.innerText.trim() !== el.innerText.trim() && kept(b) === kept(el))
    if (twin) report('cut too short', `"${words(el)}" and "${words(twin)}" look the same: "${kept(el)}…"`)
  })
  // What a list shows as chosen is cut inside it, where nothing else can measure it.
  const ruler = document.createElement('canvas').getContext('2d')
  for (const el of elements.filter((el) => el.matches('select'))) {
    const s = css(el)
    ruler.font = s.font
    const text = el.selectedOptions[0]?.text ?? ''
    // The arrow that Windows draws takes its own room.
    const arrow = s.appearance === 'none' ? 0 : 18
    const [wide, room] = [ruler.measureText(text).width, el.clientWidth - parseFloat(s.paddingLeft) - parseFloat(s.paddingRight) - arrow]
    if (wide > room + 1 && text.length < 32) report('choice cut', `"${text}": ${px(room)} px of ${px(wide)}`)
  }
  // The keyboard would take the whole interface up, and no wheel brings it back. A page whose `main` doesn't scroll by itself,
  // such as the one of the phone, scrolls as a whole.
  const sheet = document.scrollingElement
  if (sheet.scrollHeight > innerHeight && main && css(main).overflowY !== 'visible') {
    const low = [...document.querySelectorAll('main *')].filter((el) => ['absolute', 'fixed'].includes(css(el).position) && el.getBoundingClientRect().bottom + main.scrollTop > innerHeight && (!el.offsetParent || el.offsetParent === document.body))
    report('the window scrolls', `${sheet.scrollHeight} px in ${innerHeight}${low[0] ? `, because of ${name(low[0])}` : ''}`)
  }
  // What takes the room that is left (`data-fills`, with the least that it takes) may only make the page scroll when that doesn't fit.
  for (const el of main?.querySelectorAll('[data-fills]') ?? []) {
    const extra = main.scrollHeight - main.clientHeight
    if (extra > 1 && box(el).height - Number(el.dataset.fills) > 1) report('makes the page scroll', `${name(el)} could be ${px(Math.min(extra, box(el).height - Number(el.dataset.fills)))} px shorter`)
  }
  if (document.documentElement.scrollWidth > innerWidth) report('horizontal scroll', `the window: ${document.documentElement.scrollWidth} px in ${innerWidth}`)

  // The tooltip of the browser is a white box with another letter, which also takes a second to come. The pages of the phone
  // have no other.
  if (window.__ALKALINE__) for (const el of elements) if (el.title) report('tooltip of another kind', `${name(el)}: "${short(el.title)}"`)

  /* ── Controls ── */
  const kindOf = (el) => {
    if (el.matches('[role="switch"]')) return 'toggle'
    if (el.matches('[role="radiogroup"].inline-flex')) return 'segmented'
    if (el.matches('[role="radio"]')) return el.closest('.inline-flex[role="radiogroup"]') ? 'segment' : 'choice'
    if (el.matches('select')) return 'select'
    if (el.matches('input[type="range"]')) return 'slider'
    if (el.matches('input[type="checkbox"], input[type="radio"]')) return 'checkbox'
    if (el.matches('input')) return 'input'
    if (el.matches('textarea')) return 'textarea'
    if (el.matches('button')) {
      if (el.matches('header button') && box(el).height > 40) return 'window button'
      if (el.matches('[aria-expanded]') && box(el).width > 300) return 'fold'
      if (!isSurface(el) && !el.innerText.trim()) return 'icon button'
      return isSurface(el) ? 'button' : 'text button'
    }
    if (el.matches('a[href]')) return 'link'
    if (el.matches('span.rounded-full.inline-flex')) return 'badge'
    return null
  }
  const controls = elements.flatMap((el) => {
    const kind = kindOf(el)
    if (!kind) return []
    const r = box(el)
    const visible = meet(r, clip(el))
    return empty(visible) ? [] : [{ el, kind, r, visible }]
  })
  for (const c of controls) {
    if (!['segment', 'choice', 'fold', 'textarea', 'link', 'text button'].includes(c.kind)) (sizes[c.kind] ??= {})[px(c.r.height)] ??= words(c.el) || c.el.getAttribute('aria-label') || '?'
    // 3. A control that the box around it cuts.
    if (c.r.left < c.visible.left - 1 || c.r.right > c.visible.right + 1) report('control cut', `${name(c.el)} ${px(c.r.left)}–${px(c.r.right)}, seen ${px(c.visible.left)}–${px(c.visible.right)}`)
    // The options fill the frame around them.
    const spare = c.kind === 'segmented' ? c.r.right - Math.max(...[...c.el.children].map((o) => box(o).right)) : 0
    // In more than one line, the last option of each line leaves some.
    if (spare > (c.r.height > 40 ? 90 : 6)) report('options in a corner', `${name(c.el)}: ${px(spare)} px left over`)
    // 4. A control that nobody can name.
    if (c.kind !== 'badge' && c.kind !== 'segmented' && !c.el.innerText?.trim() && !c.el.getAttribute('aria-label') && !c.el.closest('label') && !c.el.getAttribute('aria-labelledby')) report('control without a name', c.el.outerHTML.slice(0, 120))
  }

  /* ── What is on top of what ── */
  const over = (a, b) => Math.min(a.right, b.right) - Math.max(a.left, b.left) > 1 && Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > 1
  // The box of a line has room for accents and descenders: only the letters count.
  const letters = (r) => {
    const h = r.bottom - r.top
    return { left: r.left, right: r.right, top: r.top + h * 0.2, bottom: r.bottom - h * 0.2 }
  }
  const shown = texts.filter((t) => !t.hidden).map((t) => ({ ...t, core: letters(t.visible) }))
  // What floats over the page, such as a menu, is only compared with itself.
  const layers = new Map()
  const layer = (el) => {
    if (!el || el === root) return null
    const known = layers.get(el)
    if (known !== undefined) return known
    const s = css(el)
    const own = s.position === 'fixed' || (s.position === 'absolute' && s.zIndex !== 'auto' && isSurface(el)) ? el : layer(el.parentElement)
    layers.set(el, own)
    return own
  }
  // A button inside a field is right when the padding of the field keeps room for it.
  const inPadding = (field, r) => {
    const s = css(field)
    const f = box(field)
    if (r.left < f.left || r.right > f.right || r.top < f.top || r.bottom > f.bottom) return false
    return r.left >= f.right - parseFloat(s.paddingRight) - 1 || r.right <= f.left + parseFloat(s.paddingLeft) + 1 || r.top >= f.bottom - parseFloat(s.paddingBottom) - 1
  }
  const isField = (c) => c.kind === 'input' || c.kind === 'textarea'
  // The words of a sentence are as near as its spaces. The texts of different blocks need more than that.
  const paragraph = (el) => {
    let e = el
    // What is inside of an inline box, such as a lock and its word, is part of the sentence too.
    while (e.parentElement && (/^(inline|contents)/.test(css(e).display) || /^inline-/.test(css(e.parentElement).display))) e = e.parentElement
    return e
  }
  for (let i = 0; i < shown.length; i++) {
    const a = shown[i]
    // 5. Texts over texts.
    for (let k = i + 1; k < shown.length; k++) {
      const b = shown[k]
      if (a.el === b.el || layer(a.el) !== layer(b.el)) continue
      if (over(a.core, b.core)) report('text over text', `"${short(a.text)}" and "${short(b.text)}"`)
      else if (sideBySide(a.visible, b.visible)) {
        const gap = Math.max(a.visible.left, b.visible.left) - Math.min(a.visible.right, b.visible.right)
        if (gap < 3 && !a.spaced && !b.spaced && paragraph(a.el) !== paragraph(b.el)) report('texts touch', `"${short(a.text)}" and "${short(b.text)}": ${px(gap)} px`)
      }
    }
    // 6. Texts over controls. A unit written inside an input is right when the input keeps room for it.
    for (const c of controls) {
      if (c.kind === 'segmented' || c.el.contains(a.el) || a.el.contains(c.el) || !over(a.core, c.visible) || layer(a.el) !== layer(c.el)) continue
      if (isField(c)) {
        if (!inPadding(c.el, a.visible)) report('text over control', `"${short(a.text)}" has no room in ${name(c.el)}`)
        continue
      }
      report('text over control', `"${short(a.text)}" and ${name(c.el)}`)
    }
  }
  // 46. Texts over boxes that aren't theirs, such as a second line over the bar below. What one covers on purpose is placed there.
  const floats = (el) => /absolute|fixed|sticky/.test(css(el).position)
  for (const el of elements) {
    if (!isSurface(el) || floats(el) || controls.some((c) => c.el === el || c.el.contains(el))) continue
    const r = meet(box(el), clip(el.parentElement))
    if (empty(r)) continue
    const on = shown.find((t) => !el.contains(t.el) && !t.el.contains(el) && over(t.core, r) && layer(t.el) === layer(el))
    if (on) report('text over another box', `"${short(on.text)}" over ${name(el)}`)
  }
  // A chart is one image: what is written in it can't be seen from here, so nothing may stand on it but its own words.
  for (const chart of elements.filter((el) => el.matches('canvas'))) {
    const r = meet(box(chart), clip(chart.parentElement))
    if (empty(r)) continue
    const on = [...controls.filter((c) => over(c.visible, r) && layer(c.el) === layer(chart) && !chart.parentElement.contains(c.el)).map((c) => name(c.el)), ...shown.filter((t) => over(t.core, r) && layer(t.el) === layer(chart) && !chart.parentElement.contains(t.el)).map((t) => `"${short(t.text)}"`)]
    if (on.length) report('something over a chart', `${on.slice(0, 3).join(', ')} over "${chart.getAttribute('aria-label') ?? 'canvas'}"`)
    // It has as many pixels as it takes on the screen, or else the browser stretches it: a blur, and more work per frame.
    const full = box(chart)
    // The browser keeps places in 1/64 of a pixel.
    const snap = (v) => Math.round(Math.round(v * devicePixelRatio * 64) / 64)
    const pixels = (from, to) => snap(to) - snap(from)
    const [w, h] = [pixels(full.left, full.right), pixels(full.top, full.bottom)]
    if (chart.tabIndex === 0 && (chart.width !== w || chart.height !== h)) report('chart stretched', `"${short(chart.getAttribute('aria-label') ?? 'canvas')}" has ${chart.width}×${chart.height} pixels for ${w}×${h}`)
    // 47 and 48. The words on it: whole, and none over another or right beside it.
    const drawn = window.__DRAWN__?.get(chart) ?? []
    drawn.forEach((a, i) => {
      if (a.left < -0.5 || a.top < -0.5 || a.right > chart.width + 0.5 || a.bottom > chart.height + 0.5) report('words of a drawing cut', `"${short(a.text)}" ${px(a.left)}–${px(a.right)}, ${px(a.top)}–${px(a.bottom)} in ${chart.width}×${chart.height}, "${short(chart.getAttribute('aria-label') ?? 'canvas')}"`)
      const under = drawn.slice(i + 1).find((b) => Math.min(a.right, b.right) - Math.max(a.left, b.left) > -3 && Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > 1)
      if (under) report('words of a drawing over others', `"${short(a.text)}" and "${short(under.text)}", "${short(chart.getAttribute('aria-label') ?? 'canvas')}"`)
    })
  }
  // 7. Controls over controls.
  for (let i = 0; i < controls.length; i++)
    for (let k = i + 1; k < controls.length; k++) {
      const [a, b] = [controls[i], controls[k]]
      if (a.el.contains(b.el) || b.el.contains(a.el) || !over(a.visible, b.visible) || layer(a.el) !== layer(b.el)) continue
      if (!(isField(a) && inPadding(a.el, b.visible)) && !(isField(b) && inPadding(b.el, a.visible))) report('control over control', `${name(a.el)} and ${name(b.el)}`)
    }
  // 8. Icons over texts.
  for (const svg of elements.filter((el) => el.matches('svg.lucide'))) {
    const r = meet(box(svg), clip(svg.parentElement))
    if (empty(r)) continue
    const on = shown.find((t) => over(t.core, r) && !css(svg).position.match(/absolute|fixed/) && layer(t.el) === layer(svg))
    if (on) report('icon over text', `${svg.getAttribute('class').match(/lucide-[\w-]+/)?.[0]} and "${short(on.text)}"`)
  }

  /* ── Rows ── */
  const region = (el) => el.closest('aside, header, main, dialog')
  const rowOf = (a, b) => {
    if (region(a) !== region(b)) return null
    for (let e = a.parentElement, depth = 0; e && depth < 6; e = e.parentElement, depth++) {
      if (!e.contains(b)) continue
      const s = css(e)
      return e.tagName === 'TR' || ((s.display === 'flex' || s.display === 'inline-flex') && s.flexDirection.startsWith('row')) || s.display === 'grid' ? e : null
    }
    return null
  }
  // Beside a block with several lines, a control is on the center of the block or on its first line, not on the others.
  const center = (c, row) => {
    const side = [...row.children].find((e) => e.contains(c.el))
    if (!side || side === c.el || box(side).height <= 36.5) return middle(c.r)
    if (/center|normal/.test(css(row).alignItems)) return middle(box(side))
    return c.r.top - box(side).top < 14 ? middle(c.r) : null
  }
  const boxed = ['button', 'select', 'input', 'segmented', 'icon button']
  /** A box of one line, such as a chip with the button that takes it away: for the rest of the row, it is the control. */
  const chipOf = (c) => {
    const around = surfaceOf(c.el.parentElement)
    return around && box(around).height <= 40 ? around : null
  }
  const lined = controls.filter((c) => !['segment', 'choice', 'fold', 'textarea', 'link', 'slider', 'window button'].includes(c.kind))
  for (let i = 0; i < lined.length; i++)
    for (let k = i + 1; k < lined.length; k++) {
      const [a, b] = [lined[i], lined[k]]
      if (a.el.contains(b.el) || b.el.contains(a.el) || !sideBySide(a.r, b.r) || layer(a.el) !== layer(b.el)) continue
      const gap = Math.max(a.r.left, b.r.left) - Math.min(a.r.right, b.r.right)
      const row = gap <= 48 && rowOf(a.el, b.el)
      if (!row) continue
      const [y, z] = [center(a, row), center(b, row)]
      if (y === null || z === null) continue
      // Two texts of different sizes share the line under the letters, and not the center.
      const written = a.kind === 'text button' && b.kind === 'text button' && css(row).alignItems === 'baseline'
      // 9. Neighbors in a row share the same center, and the ones with a box share the same height.
      if (!written && Math.abs(y - z) > 1 && Math.abs(middle(a.r) - middle(b.r)) > 1) report('off center in the row', `${a.kind} ${name(a.el)} and ${b.kind} ${name(b.el)}: ${px(y)} and ${px(z)}`)
      const [m, n] = [a, b].map((c) => (chipOf(a) === chipOf(b) || !chipOf(c) ? c.r : box(chipOf(c))).height)
      if (boxed.includes(a.kind) && boxed.includes(b.kind) && Math.abs(m - n) > 0.6) report('heights differ in the row', `${a.kind} ${name(a.el)} ${px(m)} px and ${b.kind} ${name(b.el)} ${px(n)} px`)
    }
  // 10. The label of a control, in a single line, on the center of it. However tall the box around the line is.
  for (const c of lined)
    for (const t of shown) {
      if (c.el.contains(t.el) || !sideBySide(c.r, t.line)) continue
      const around = surfaceOf(t.el)
      const words = around && !around.contains(c.el) && box(around).height <= 60 ? box(around) : t.line
      const gap = Math.max(c.r.left, words.left) - Math.min(c.r.right, words.right)
      const row = gap <= 32 && rowOf(c.el, t.el)
      if (!row || row.tagName === 'TR') continue
      const side = [...row.children].find((e) => e.contains(t.el))
      if (!side || (box(side).height >= 32 && shown.some((o) => side.contains(o.el) && !level(o.line, t.line)))) continue
      // Words over a bar are centered together with it.
      const bar = side.querySelector('[role="progressbar"], [role="meter"]')
      const line = bar && !level(box(bar), t.line) ? box(side) : t.line
      if (Math.abs(middle(c.r) - middle(line)) > 2) report('off center in the row', `"${short(t.text)}" and ${c.kind} ${name(c.el)}: ${px(middle(line))} and ${px(middle(c.r))}`)
    }

  // 20. A button without edges shows only its text or its icon: that is what lines up with the end of the card, and not the
  // invisible box around it. One that stays pressed shows the box.
  const inkOf = (c) => {
    const all = [...texts.filter((t) => c.el.contains(t.el)).map((t) => t.line), ...[...c.el.querySelectorAll('svg')].map(box)]
    return { left: Math.min(...all.map((r) => r.left)), right: Math.max(...all.map((r) => r.right)) }
  }
  for (const c of controls) {
    if (!['text button', 'icon button'].includes(c.kind) || c.el.matches('[aria-pressed]') || c.el.closest('td, th, header:not(main header)')) continue
    const card = surfaceOf(c.el.parentElement)
    // Two buttons can share a box, such as the two formats of a file, and then the box is what lines up.
    if (!card || chipOf(c)) continue
    const [r, s, ink] = [box(card), css(card), inkOf(c)]
    const left = r.left + parseFloat(s.borderLeftWidth) + parseFloat(s.paddingLeft)
    const right = r.right - parseFloat(s.borderRightWidth) - parseFloat(s.paddingRight)
    if (Math.abs(c.r.left - left) <= 2 && ink.left - left > 3 && c.r.width < r.width / 2) report('button out of line', `${name(c.el)} starts ${px(ink.left - left)} px after the content of its card`)
    if (Math.abs(c.r.right - right) <= 2 && right - ink.right > 3 && c.r.width < r.width / 2) report('button out of line', `${name(c.el)} ends ${px(right - ink.right)} px before the content of its card`)
  }

  // 24. What starts a line of a card starts where its neighbors do. A few pixels of difference are a mistake, and not an indent.
  const free = (t) => !/center|right|end/.test(css(t.el).textAlign)
  /** The dot of a list and the color of a legend. */
  const mark = (el) => el.childElementCount === 0 && box(el).width <= 16 && box(el).height <= 16 && !el.innerText?.trim() && !el.matches('input, button, svg') && isSurface(el)
  /** A mark in the middle of the place of an icon lines up with the icons by that place. */
  const placeOfMark = (el) => {
    const [r, p] = [box(el), box(el.parentElement)]
    const icons = p.width <= 24 && el.parentElement.childElementCount === 1 && !el.parentElement.innerText?.trim()
    return icons && Math.abs(r.left - p.left - (p.right - r.right)) < 1 ? p : r
  }
  /** The card, or a part of one that has a margin of its own, such as what opens below a title. */
  const placeOf = (el) => {
    for (let e = el; e && e !== document.body; e = e.parentElement) {
      if (isSurface(e)) return e
      if (parseFloat(css(e).paddingLeft) >= 12 && parseFloat(css(e).paddingRight) >= 12 && box(e).width >= 200 && !e.matches('td, th, button, label, input, select, textarea, main')) return e
    }
    return null
  }
  /** Where it ends was chosen, and doesn't depend on how long the words of its line are, such as a badge after a name. */
  const placed = (el) => {
    const card = placeOf(el.parentElement)
    for (let e = el; e !== card && e !== document.body; e = e.parentElement) {
      const [s, p] = [css(e), css(e.parentElement)]
      if (/right|end/.test(p.textAlign) || s.position === 'absolute' || p.display === 'grid') return true
      const row = /flex/.test(p.display) && p.flexDirection.startsWith('row')
      if (row && (/space-between|end/.test(p.justifyContent) || [...e.parentElement.children].some((o) => parseFloat(css(o).flexGrow) > 0))) return true
      // As wide as what is around it, or as wide as its words.
      const side = s.alignSelf === 'auto' ? p.alignItems : s.alignSelf
      if (/flex/.test(p.display) ? row || !/normal|stretch/.test(side) : /^inline/.test(s.display)) return !row && /end/.test(side)
    }
    return true
  }
  const pieces = [
    ...shown.filter((t) => free(t) && !t.el.closest('pre, svg')).map((t) => ({ el: t.el, r: t.visible, label: `"${short(t.text)}"` })),
    ...controls.filter((c) => !['text button', 'icon button', 'link', 'segment'].includes(c.kind)).map((c) => ({ el: c.el, r: c.visible, label: name(c.el), own: true, box: placed(c.el) })),
    ...elements.filter((el) => (el.matches('svg.lucide, canvas, [role="progressbar"], [role="meter"]') || mark(el)) && !el.closest('button')).map((el) => ({ el, r: meet(placeOfMark(el), clip(el.parentElement)), label: name(el), own: true, box: true })),
  ].filter((p) => !empty(p.r))
  const byCard = Map.groupBy(pieces, (p) => placeOf(p.own ? p.el.parentElement : p.el))
  // What is at the end of its place: a number of the last column, for example.
  const ending = Map.groupBy(shown.filter((t) => /right|end/.test(css(t.el).textAlign) && !empty(t.visible)).map((t) => ({ el: t.el, r: t.visible, label: `"${short(t.text)}"`, box: true })), (p) => placeOf(p.el))
  const framed = Map.groupBy(elements.filter((el) => isSurface(el) && box(el).width > 16 && !el.closest('table, button') && placed(el)), (el) => placeOf(el.parentElement))
  for (const card of new Set([...byCard.keys(), ...framed.keys(), ...ending.keys()])) {
    if (!card || box(card).height < 56) continue
    const all = byCard.get(card) ?? []
    const s = css(card)
    const inside = { left: box(card).left + parseFloat(s.borderLeftWidth) + parseFloat(s.paddingLeft), right: box(card).right - parseFloat(s.borderRightWidth) - parseFloat(s.paddingRight) }
    // The width of its words decides where the second column of a table starts, and so do the others. A value decides
    // where the label of a mark on a bar starts: the space before it has its share written on it.
    const loose = (p) => p.el.closest('td:not(:first-child), th:not(:first-child)') || p.el.previousElementSibling?.style?.flexGrow
    const starts = all.filter((p) => !loose(p) && !all.some((o) => o !== p && level(o.r, p.r) && o.r.left < p.r.left - 0.5))
    // The name of the program is larger than the list below it.
    const reach = card.matches('aside') ? 4 : 8
    const near = (x, y) => Math.abs(x - y) > 0.75 && Math.abs(x - y) <= reach
    const at = (x) => starts.filter((o) => Math.abs(o.r.left - x) <= 0.75).length
    const odd = starts.find((p) => {
      const others = starts.filter((o) => near(o.r.left, p.r.left)).map((o) => at(o.r.left))
      // In the middle of the card, where it starts depends on how long it is.
      const centered = Math.abs((p.r.left + p.r.right) / 2 - (inside.left + inside.right) / 2) < 1 && !near(p.r.left, inside.left)
      return !centered && Math.max(0, ...others) >= 2 && Math.max(...others) > at(p.r.left)
    })
    if (odd) report('almost in line', `${odd.label} starts at ${px(odd.r.left)}, the others of ${name(card)} at ${[...new Set(starts.filter((o) => near(o.r.left, odd.r.left)).map((o) => px(o.r.left)))].join(', ')}`)
    // And a control near the right margin of the card is on it, and so are the edge of a box and the end of a number.
    const edges = (framed.get(card) ?? []).map((el) => ({ el, r: meet(box(el), clip(el.parentElement)), label: name(el), box: true })).filter((p) => !empty(p.r))
    // A drawing without a margin places what it has by itself.
    if (!parseFloat(s.paddingLeft) && !parseFloat(s.paddingRight)) continue
    const late = [...all, ...edges, ...(ending.get(card) ?? [])].find((p) => p.box && near(p.r.right, inside.right) && !all.some((o) => o.el !== p.el && level(o.r, p.r) && o.r.right > p.r.right + 0.5))
    if (late) report('almost in line', `${late.label} ends at ${px(late.r.right)}, the content of ${name(card)} at ${px(inside.right)}`)
    const early = [...starts, ...edges].find((p) => near(p.r.left, inside.left) && !all.some((o) => o.el !== p.el && level(o.r, p.r) && o.r.left < p.r.left - 0.5))
    if (early && early !== odd) report('almost in line', `${early.label} starts at ${px(early.r.left)}, the content of ${name(card)} at ${px(inside.left)}`)
  }

  // 41. The bar of a list that scrolls stays over the margin of its card: what is inside ends where the rest does, with it
  // or without it. In a box of its own, the bar is part of the margin of the right side.
  for (const el of elements) {
    const s = css(el)
    if (!/auto|scroll/.test(s.overflowY) || el === main) continue
    const [card, around] = [surfaceOf(el.parentElement), el.parentElement]
    const [edge, right] = [parseFloat(s.borderLeftWidth), parseFloat(s.paddingRight)]
    if (card && !isSurface(el) && box(el).right > box(card).right + 0.5) report('bar outside its card', `${name(el)} goes to ${px(box(el).right)}, and ${name(card)} ends at ${px(box(card).right)}`)
    const bar = el.offsetWidth - el.clientWidth - edge - parseFloat(s.borderRightWidth)
    // The browser only tells the width of the bar in whole pixels, and at 125% it has a fraction.
    const slack = devicePixelRatio % 1 ? 1.25 : 0.75
    if (el.scrollHeight <= el.clientHeight || bar <= 0) continue
    // 44. A button on a field, such as the one that sends a message, isn't in the way of the bar.
    const [r, track] = [box(el), getComputedStyle(el, '::-webkit-scrollbar-track')]
    const strip = meet({ left: r.right - parseFloat(s.borderRightWidth) - bar, right: r.right, top: r.top + (parseFloat(track.marginTop) || 0), bottom: r.bottom - (parseFloat(track.marginBottom) || 0) }, clip(el.parentElement))
    for (const c of controls) if (!c.el.contains(el) && !el.contains(c.el) && layer(c.el) === layer(el) && over(c.visible, strip)) report('control over a scrollbar', `${name(c.el)} over the one of ${name(el)}`)
    // 43. Its room is there before the bar is, or what is inside moves when the list grows.
    if (s.scrollbarGutter === 'auto') report('moves when its scrollbar appears', `${name(el)}, by ${px(bar)} px`)
    const whole = card && box(el).left - box(card).left - parseFloat(css(card).borderLeftWidth) <= 1 && box(card).right - box(el).right - parseFloat(css(card).borderRightWidth) <= 1
    if (isSurface(el) || whole) {
      const both = s.scrollbarGutter.includes('both-edges')
      // The margin of the rows counts as well.
      const inner = (side) => {
        let sum = 0
        for (let e = el; e && box(e).width > el.clientWidth * 0.7; e = e.firstElementChild) sum += parseFloat(css(e)[side])
        return sum
      }
      const [a, b] = [inner('paddingLeft') + (both ? bar / 2 : 0), inner('paddingRight') + (both ? bar / 2 : bar)]
      if (Math.abs(a - b) > slack && Math.abs(a - b) < bar + 4) report('narrower because of its scrollbar', `${name(el)} has ${px(a)} px on the left and ${px(b)} px on the right`)
    // What is centered between two equal margins ends where it should.
    } else if (card && !(s.textAlign === 'center' && s.scrollbarGutter.includes('both-edges'))) {
      const p = css(around)
      const end = box(around).right - parseFloat(p.borderRightWidth) - parseFloat(p.paddingRight)
      const here = box(el).left + edge + el.clientWidth - right
      if (end - here > slack && end - here < bar + 8) report('narrower because of its scrollbar', `${name(el)} ends at ${px(here)}, what is around it at ${px(end)}`)
    }
  }

  /* ── Cards side by side ── */
  const block = (el) => isSurface(el) && box(el).height >= 56 && box(el).width >= 80 && !el.matches('table, thead, tbody, tr, td, th, main, canvas, input, textarea')
  const extent = (el) => {
    if (block(el)) return box(el)
    const inside = [...el.querySelectorAll('*')].filter((e) => seen(e) && block(e) && box(e).width > box(el).width * 0.7).map(box)
    return inside.length ? { left: box(el).left, right: box(el).right, top: Math.min(...inside.map((r) => r.top)), bottom: Math.max(...inside.map((r) => r.bottom)), height: 0 } : null
  }
  const big = (el) => shown.find((t) => el.contains(t.el) && parseFloat(css(t.el).fontSize) >= 20)
  for (const el of elements) {
    const s = css(el)
    if (!(s.display === 'grid' || (s.display === 'flex' && s.flexDirection.startsWith('row'))) || el.contains(main)) continue
    // 13. Blocks of a row that are equal have their big number in the same line, with a card around them or not.
    const numbers = [...el.children].filter(seen).map((child) => ({ r: box(child), n: big(child) })).filter((x) => x.n)
    for (let i = 1; i < numbers.length; i++) {
      const [a, b] = [numbers[i - 1], numbers[i]]
      if (Math.abs(a.r.top - b.r.top) > 1 || !sideBySide(a.r, b.r) || a.n.el.className !== b.n.el.className || css(a.n.el).fontSize !== css(b.n.el).fontSize) continue
      if (Math.abs(a.n.line.top - b.n.line.top) > 1) report('numbers out of line', `"${short(a.n.text)}" at ${px(a.n.line.top)}, "${short(b.n.text)}" at ${px(b.n.line.top)}`)
    }
    const cards = [...el.children].filter(seen).map((child) => ({ child, r: extent(child) })).filter((c) => c.r)
    for (let i = 1; i < cards.length; i++) {
      const [a, b] = [cards[i - 1], cards[i]]
      if (!sideBySide(a.r, b.r)) continue
      // 11. Cards of the same row start and end together.
      if (Math.abs(a.r.top - b.r.top) > 0.6 || Math.abs(a.r.bottom - b.r.bottom) > 0.6) report('cards out of line', `"${words(a.child)}" ${px(a.r.top)}–${px(a.r.bottom)} and "${words(b.child)}" ${px(b.r.top)}–${px(b.r.bottom)}`)
      // 12. And their titles share the same line.
      const [p, q] = [a.child, b.child].map((c) => c.querySelector('h2'))
      if (p && q && seen(p) && seen(q) && css(p).fontSize === css(q).fontSize) {
        const [y, z] = [box(p).top - a.r.top, box(q).top - b.r.top]
        if (Math.abs(y - z) > 0.6 && Math.abs(y - z) < 16) report('titles out of line', `"${words(p)}" ${px(y)} px below the top of its card, "${words(q)}" ${px(z)} px`)
      }
      // 49. So do two charts of the same height: a title in two lines above one of them would push it down.
      const [c, d] = [a.child, b.child].map((x) => [...x.querySelectorAll('canvas')].find(seen))
      if (c && d && Math.abs(box(c).height - box(d).height) < 1 && Math.abs(box(c).top - box(d).top) > 0.6) report('charts out of line', `"${words(a.child)}" at ${px(box(c).top)} and "${words(b.child)}" at ${px(box(d).top)}`)
    }
  }
  // 14. The cards of a page share the same left and right edges.
  const page = main?.querySelector('.max-w-\\[1480px\\]')
  if (page && root === document.body) {
    const s = css(page)
    const left = box(page).left + parseFloat(s.paddingLeft)
    const right = box(page).right - parseFloat(s.paddingRight)
    for (const child of page.children) {
      if (!seen(child)) continue
      const inside = block(child) ? [child] : [...child.querySelectorAll('*')].filter((e) => seen(e) && block(e))
      if (!inside.length) continue
      const l = Math.min(...inside.map((e) => box(e).left))
      const r = Math.max(...inside.map((e) => box(e).right))
      if (Math.abs(l - left) > 1 || Math.abs(r - right) > 1) report('off the edges of the page', `"${words(child)}" ${px(l)}–${px(r)}, the page ${px(left)}–${px(right)}`)
    }
  }

  // 21. Equal blocks side by side start their first text in the same line. A `button` centers what it holds, whatever the
  // height of its neighbor. The labels of numbers that share a line end together instead.
  const first = (el) => shown.find((t) => el.contains(t.el))
  const atEnd = (el, top) => el !== top && (css(el).alignSelf.endsWith('end') || atEnd(el.parentElement, top))
  for (const el of elements) {
    if (!/grid|flex/.test(css(el).display) || el.children.length < 2) continue
    const same = [...el.children].filter(seen)
    for (let i = 1; i < same.length; i++) {
      const [a, b] = [same[i - 1], same[i]]
      if (a.tagName !== b.tagName || a.className !== b.className || !sideBySide(box(a), box(b)) || Math.abs(box(a).top - box(b).top) > 0.6) continue
      const [p, q] = [first(a), first(b)]
      if (p && q && css(p.el).fontSize === css(q.el).fontSize && !atEnd(p.el, a) && Math.abs(p.line.top - q.line.top) > 0.6) report('first lines out of line', `"${short(p.text)}" at ${px(p.line.top)} and "${short(q.text)}" at ${px(q.line.top)}`)
    }
  }
  // 22. The rows of a list with the same lines have the same height. A line that begins with a badge is taller than one of words,
  // and a button beside the lines isn't one of them. What has a list of its own is a part of the page, and not a row.
  const linesOf = (el) => {
    const buttons = [...el.querySelectorAll('button')].filter((b) => isSurface(b) && box(b).height <= 40)
    const all = texts.filter((t) => el.contains(t.el) && !buttons.some((b) => b.contains(t.el))).map((t) => ({ y: middle(t.line), x: t.line.left, badge: Boolean(t.el.closest('span.rounded-full.inline-flex')) }))
    const lines = []
    for (const t of all.sort((a, b) => a.y - b.y)) {
      const last = lines.at(-1)
      if (!last || t.y - last.y > 9) lines.push(t)
      else if (t.x < last.x) Object.assign(last, { x: t.x, badge: t.badge })
    }
    const inside = [...el.querySelectorAll('*')]
    const bars = inside.filter((e) => e.matches('[role="progressbar"], [role="meter"]'))
    const boxes = inside.filter((e) => box(e).height > 40 && isSurface(e))
    return `${lines.map((l) => (l.badge ? 'badges' : 'words'))} ${bars.length} ${boxes.length}`
  }
  for (const el of elements.filter((e) => e.matches('ul, ol, dl') || (e.children.length > 2 && !e.matches('tbody, tr, svg, main')))) {
    const rows = [...el.children].filter((c) => seen(c) && c.tagName === el.lastElementChild.tagName && c.className === el.children[Math.min(1, el.children.length - 1)].className)
    if (rows.length < 3 || rows.some((r, i) => block(r) || r.querySelector('ul, ol, table') || (i && sideBySide(box(rows[i - 1]), box(r))))) continue
    const known = new Map()
    // The first and the last ones leave out the space that would touch the edges of the card.
    for (const row of rows.slice(1, -1)) {
      const lines = linesOf(row)
      const h = box(row).height
      const other = known.get(lines)
      if (other === undefined) known.set(lines, { h, row })
      else if (Math.abs(other.h - h) > 1 && Math.abs(other.h - h) < 14) {
        report('uneven rows in a list', `"${words(row)}" ${px(h)} px and "${words(other.row)}" ${px(other.h)} px`)
        break
      }
    }
  }

  // 23. A headline number stays with the words around it: far from them, nobody knows what it is about. Beside a bigger number,
  // whose bottom it shares, a small one is up to 10 px below its label.
  for (const el of elements.filter((e) => parseFloat(css(e).fontSize) >= 20 && !e.matches('h1, h2, h3') && /\d|—/.test(e.innerText)))
    for (const other of [el.previousElementSibling, el.nextElementSibling]) {
      if (!other || !seen(other) || !other.innerText.trim() || parseFloat(css(other).fontSize) > 15 || Math.abs(box(other).left - box(el).left) > 1) continue
      const away = Math.max(box(other).top - box(el).bottom, box(el).top - box(other).bottom)
      if (away > 12.5) report('number away from its words', `"${words(el)}" ${px(away)} px from "${words(other)}"`)
    }

  // 15. The rows of a table have the same height.
  for (const body of elements.filter((el) => el.matches('tbody'))) {
    const rows = [...body.rows].filter((r) => seen(r) && ![...r.cells].some((c) => c.colSpan > 1))
    const heights = rows.map((r) => px(box(r).height))
    const low = Math.min(...heights)
    const tall = rows.findIndex((_, i) => heights[i] > low + 1)
    if (tall >= 0) report('uneven rows in a table', `"${words(rows[tall])}" ${heights[tall]} px, the others ${low} px`)
  }
  // And what each cell holds is in the middle of it, so that a row reads as one line.
  const lineBox = ({ el, line }) => {
    const half = Math.max(line.height, parseFloat(css(el).lineHeight) || 0) / 2
    return { top: middle(line) - half, bottom: middle(line) + half }
  }
  const small = elements.filter((el) => el.matches('td svg, th svg') && !el.closest('button'))
  for (const cell of elements.filter((el) => el.matches('td, th') && css(el).verticalAlign === 'middle')) {
    const held = [...texts.filter((t) => cell.contains(t.el)).map(lineBox), ...controls.filter((c) => c.kind !== 'badge' && cell.contains(c.el)).map((c) => c.r), ...small.filter((el) => cell.contains(el)).map(box)]
    if (!held.length) continue
    const [r, s] = [box(cell), css(cell)]
    const own = (r.top + parseFloat(s.borderTopWidth) + parseFloat(s.paddingTop) + r.bottom - parseFloat(s.borderBottomWidth) - parseFloat(s.paddingBottom)) / 2
    const now = (Math.min(...held.map((h) => h.top)) + Math.max(...held.map((h) => h.bottom))) / 2
    if (Math.abs(now - own) > 1) report('off center in its cell', `${words(cell) ? `"${words(cell)}"` : name(cell.querySelector('input, button, svg') ?? cell)}: ${px(now)}, and the middle is ${px(own)}`)
  }

  /* ── Titles ── */
  const titles = elements.filter((el) => el.matches('h1, h2, h3, button[aria-expanded] > span:first-child'))
  for (let i = 1; i < titles.length; i++) {
    // 16. The same title twice in a row.
    const [a, b] = [titles[i - 1], titles[i]]
    if (a.innerText.trim() && a.innerText.trim() === b.innerText.trim()) report('title twice', `"${words(a)}"`)
  }

  /* ── Words ── */
  // 17. A key of the dictionary, a placeholder or a value that wasn't there, on the screen or in what is said about it.
  const raw = (text) => {
    const key = text.match(/[a-z]\w*(\.\w+)+/g)?.find((w) => window.__KEYS__.has(w))
    return key ?? text.match(/\{\w+(\|[^}]*)?\}|\b(undefined|NaN|Infinity|null)\b|\[object /)?.[0]
  }
  for (const el of elements) {
    for (const about of ['aria-label', 'data-tip', 'placeholder', 'title', 'alt']) {
      const said = el.getAttribute(about)
      if (said && !el.closest('[data-raw]') && raw(said)) report('raw text', `${raw(said)} in the ${about} "${short(said)}"`)
    }
    if (el.children.length > 0 && [...el.childNodes].every((n) => n.nodeType !== 3 || !n.data.trim())) continue
    const text = (el.innerText ?? '').replace(/\s+/g, ' ').trim()
    if (!text || el.closest('pre, code, textarea, [data-raw]')) continue
    if (raw(text)) report('raw text', `${raw(text)} in "${short(text)}"`)
    // 18. The same unit twice, and marks without a word between them.
    if (/(°[CF]|\b(?:[KMGT]?i?B(?:\/s)?|MHz|GHz|Hz|ms|RPM|FPS|W|kWh|%))\s+\1(?![\w%])/.test(text)) report('unit twice', short(text))
    if (css(el).display !== 'inline' && /\(\s*\)|\s[.,;:!?](\s|$)|[^.]\.\.(\s|$)|,,|::(\s|$)|· ·|^[·,;]|[·,;]$/.test(text)) report('loose punctuation', short(text))
  }

  /* ── Contrast ── */
  const pen = document.createElement('canvas').getContext('2d', { willReadFrequently: true })
  const rgba = (color) => {
    pen.clearRect(0, 0, 1, 1)
    pen.fillStyle = color
    pen.fillRect(0, 0, 1, 1)
    const [r, g, b, a] = pen.getImageData(0, 0, 1, 1).data
    return [r, g, b, a / 255]
  }
  const colors = new Map()
  const colorOf = (c) => colors.get(c) ?? colors.set(c, rgba(c)).get(c)
  const blend = (top, under) => [0, 1, 2].map((i) => top[i] * top[3] + under[i] * (1 - top[3])).concat(1)
  const behind = new Map()
  const background = (el) => {
    if (!el) return colorOf(getComputedStyle(document.body).backgroundColor)
    const known = behind.get(el)
    if (known) return known
    const s = css(el)
    const own = s.backgroundImage.startsWith('linear-gradient') ? s.backgroundImage.match(/rgba?\([^)]*\)|color\([^)]*\)/g)?.at(-1) : s.backgroundColor
    const c = own && !clear(own) ? colorOf(own) : null
    const result = c ? (c[3] < 1 ? blend(c, background(el.parentElement)) : c) : background(el.parentElement)
    behind.set(el, result)
    return result
  }
  const light = ([r, g, b]) => {
    const f = (v) => ((v /= 255) <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)
    return 0.2126 * f(r) + 0.7152 * f(g) + 0.0722 * f(b)
  }
  const faded = (el) => {
    let o = 1
    for (let e = el; e && e !== document.body; e = e.parentElement) o *= Number(css(e).opacity)
    return o
  }
  const pairs = new Set()
  for (const t of shown) {
    if (t.el.closest('svg, button:disabled, [aria-disabled="true"], [data-raw]') || faded(t.el) < 1) continue
    const s = css(t.el)
    const under = background(t.el)
    const ink = blend(colorOf(s.color), under)
    const [hi, lo] = [light(ink), light(under)].sort((a, b) => b - a)
    const ratio = (hi + 0.05) / (lo + 0.05)
    const large = parseFloat(s.fontSize) >= 24 || (parseFloat(s.fontSize) >= 18.6 && Number(s.fontWeight) >= 700)
    // 19. WCAG AA.
    const id = `${s.color}/${under}`
    if (ratio < (large ? 3 : 4.5) && !pairs.has(id)) {
      pairs.add(id)
      report('low contrast', `"${short(t.text)}" ${ratio.toFixed(2)}:1, ${s.color} on rgb(${under.slice(0, 3).map(Math.round)})`)
    }
  }

  return { problems, sizes, texts: texts.length, controls: controls.length }
}

/**
 * Goes over everything that explains itself with a tooltip, and tells which explanations can't be read: the ones that don't
 * appear, that leave the window, that cover what they explain, or that stay behind an open dialog. The charts explain
 * themselves with a label that follows the mouse.
 */
export async function tooltips() {
  const problems = []
  const root = document.querySelector('dialog[open]') ?? document.body
  const seen = (el) => el.checkVisibility({ opacityProperty: true, visibilityProperty: true })
  const about = [...root.querySelectorAll('[data-tip], .truncate')].filter((el) => seen(el) && !el.closest('[role="tooltip"]') && (el.dataset.tip || el.scrollWidth > el.clientWidth + 1))
  const said = new Set()
  for (const el of about) {
    const text = el.dataset.tip ?? el.innerText
    // A notice goes away by itself.
    if (said.has(text) || !el.isConnected) continue
    said.add(text)
    const out = () => ((r) => r.width < 1 || r.bottom < 0 || r.top > innerHeight)(el.getBoundingClientRect())
    const shown = () => document.querySelector('[role="tooltip"]')
    const tell = (what) => {
      el.dispatchEvent(new FocusEvent(what, { bubbles: true }))
      return new Promise((r) => setTimeout(r, 0))
    }
    // A screen that takes the focus as it opens closes the tooltip of another place, so each one has a second chance. And a list
    // of hundreds grows when its end comes near, which takes what is under it out of the window again.
    for (let times = 0; times === 0 || (times === 1 && !shown()) || (times < 10 && out()); times++) {
      await tell('focusout')
      if (out()) el.scrollIntoView({ block: 'center' })
      await tell('focusin')
      // Where a screen is still being drawn, it takes some frames more.
      for (let i = 0; i < 2 || (i < 20 && !shown()); i++) await new Promise((r) => requestAnimationFrame(r))
    }
    const tip = shown()
    const label = text.replace(/\s+/g, ' ').slice(0, 60)
    const say = (what) => problems.push({ rule: 'tooltip', text: `"${label}" ${what}` })
    if (!tip) {
      if (el.isConnected) say("doesn't appear")
    } else {
      const r = tip.getBoundingClientRect()
      const at = el.getBoundingClientRect()
      if (r.left < 0 || r.top < 0 || r.right > innerWidth || r.bottom > innerHeight) say(`leaves the window: ${Math.round(r.left)}–${Math.round(r.right)}, ${Math.round(r.top)}–${Math.round(r.bottom)}`)
      if (Math.min(r.right, at.right) - Math.max(r.left, at.left) > 1 && Math.min(r.bottom, at.bottom) - Math.max(r.top, at.top) > 1) say('covers what it explains')
      if (root !== document.body && !tip.matches(':popover-open') && !root.contains(tip)) say('stays behind the dialog')
      if (tip.scrollWidth > tip.clientWidth + 1) say('is cut')
      // Its width is the one of its words, wherever it is.
      const { left } = tip.style
      tip.style.left = '0px'
      const free = tip.getBoundingClientRect().width
      tip.style.left = left
      if (free > r.width + 1) say(`is squeezed: ${Math.round(r.width)} px of ${Math.round(free)}`)
    }
    await tell('focusout')
  }
  // And the label that follows the mouse over a chart, at its ends and at the place where it changes sides.
  const charts = [...root.querySelectorAll('canvas[tabindex="0"]')].filter(seen)
  for (const chart of charts) {
    chart.scrollIntoView({ block: 'center' })
    const r = chart.getBoundingClientRect()
    for (const part of [0.12, 0.49, 0.53, 0.98]) {
      chart.dispatchEvent(new PointerEvent('pointermove', { bubbles: true, clientX: r.left + r.width * part }))
      await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)))
      const tip = document.getElementById(chart.getAttribute('aria-describedby'))
      if (!tip) continue
      const t = tip.getBoundingClientRect()
      const room = { left: 0, right: innerWidth, top: 0, bottom: innerHeight }
      for (let e = tip.parentElement; e; e = e.parentElement) {
        const s = getComputedStyle(e)
        const b = e.getBoundingClientRect()
        if (s.overflowX !== 'visible') [room.left, room.right] = [Math.max(room.left, b.left), Math.min(room.right, b.right)]
        if (s.overflowY !== 'visible') [room.top, room.bottom] = [Math.max(room.top, b.top), Math.min(room.bottom, b.bottom)]
      }
      if (t.left < room.left || t.right > room.right || t.top < room.top || t.bottom > room.bottom)
        problems.push({ rule: 'tooltip', text: `the label of the chart "${chart.getAttribute('aria-label')?.slice(0, 40)}" at ${Math.round(part * 100)}%: ${Math.round(t.left)}–${Math.round(t.right)}, ${Math.round(t.top)}–${Math.round(t.bottom)}, seen in ${Math.round(room.left)}–${Math.round(room.right)}, ${Math.round(room.top)}–${Math.round(room.bottom)}` })
    }
    chart.dispatchEvent(new PointerEvent('pointerout', { bubbles: true, relatedTarget: document.body }))
  }
  return { problems, count: said.size + charts.length }
}
