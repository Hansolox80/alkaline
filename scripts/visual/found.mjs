// The problems that a walk found, each one once, with the conditions in which it appeared.

export function findings() {
  const found = new Map()
  return {
    /** `where` = language, size and what else was on the screen. The same phrase with other numbers is the same problem. */
    note(scene, where, { rule, text }) {
      const key = `${scene}|${rule}|${text.replace(/[\d.,–-]+/g, '#')}`
      const known = found.get(key) ?? found.set(key, { scene, rule, text, where: [] }).get(key)
      known.where.push(where)
    },
    /** Shows the list and returns how many there are. */
    print() {
      const rows = [...found.values()].sort((a, b) => a.rule.localeCompare(b.rule) || a.scene.localeCompare(b.scene))
      let rule = ''
      for (const p of rows) {
        if (p.rule !== rule) console.log(`\n== ${(rule = p.rule)} (${rows.filter((x) => x.rule === rule).length})`)
        console.log(`${p.scene}: ${p.text}\n    ${p.where.length}× ${p.where.slice(0, 3).join(' | ')}${p.where.length > 3 ? ' …' : ''}`)
      }
      return rows.length
    },
  }
}

export const verdict = (n) => (n === 0 ? 'nothing out of place' : `${n} ${n === 1 ? 'problem' : 'problems'}`)

/** What comes after `--name` in the command line. */
export function options(words) {
  const option = (name, usual) => {
    const i = words.indexOf(`--${name}`)
    return i < 0 ? usual : words[i + 1]
  }
  const list = (name, usual) => option(name, usual).split(',')
  /** `1360x816@1.25` = that window, in a screen with the scale at 125%. */
  const sizes = (usual) =>
    list('size', usual).map((s) => {
      const [width, height, scale = 1] = s.split(/[x@]/).map(Number)
      return [width, height, scale]
    })
  return { option, list, sizes }
}
