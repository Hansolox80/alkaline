// Proves that the rules of `measure.mjs` still see: each one gets a small page with its problem, which it has to find, and
// the same page put right, where nothing may be found.
//
//   node scripts/visual/check.mjs
import { launch } from './browser.mjs'
import { DRAWN } from './drawn.mjs'
import { measure, tooltips } from './measure.mjs'

const STYLE = `
  body { margin: 0; background: #1a1d20; color: #f3f5f7; font: 14px/20px sans-serif; text-wrap: pretty }
  main { display: block; height: 600px; overflow-y: auto }
  .card { border: 1px solid #444; background: #24282d; padding: 20px; box-sizing: border-box }
  .row { display: flex; align-items: center; gap: 8px }
  .badge { display: inline-flex; border: 1px solid #555; border-radius: 99px; padding: 0 8px }
  .truncate { overflow: hidden; text-overflow: ellipsis; white-space: nowrap }
  button { height: 36px; border: 1px solid #555; background: #30353b; color: #f3f5f7 }
  button.bare { border-color: transparent; background: none; padding: 0 11px }
  ul { margin: 0; padding: 0; list-style: none }
  h2 { font-size: 15px; margin: 0; line-height: 24px }
  table { border-spacing: 0 }
  ::-webkit-scrollbar { width: 10px }
  .aside { overflow-y: auto; scrollbar-gutter: stable; margin-right: -12px; padding-right: 2px }`

const button = (text, more = '') => `<button style="${more}">${text}</button>`
const two = (a, b) => `<div style="display:grid;grid-template-columns:1fr 1fr;gap:20px;align-items:start"><div class="card" style="${a}"><h2>One</h2></div><div class="card" style="${b}"><h2>Two</h2></div></div>`
/** A canvas with these words: `see` writes them. */
const drawing = (...words) => `<canvas width="200" height="100" style="display:block" data-write='${JSON.stringify(words)}'></canvas>`
const charts = (...above) => `<div style="display:grid;grid-template-columns:1fr 1fr;gap:20px">${above.map((lines) => `<div class="card"><p>${lines}</p><canvas width="120" height="40" style="display:block"></canvas></div>`).join('')}</div>`
const text = 'A long sentence that has no room in such a small place'

/** rule: [wrong, right] */
const CASES = {
  'text outside its box': [`<div class="card" style="width:120px;white-space:nowrap">${text}</div>`, `<div class="card" style="width:120px">${text}</div>`],
  'text cut without a tooltip': [`<div style="width:90px;overflow:hidden;white-space:nowrap">${text}</div>`, `<div class="truncate" style="width:90px">${text}</div>`],
  'cut without "…"': [`<div class="truncate" data-tip="${text}" style="width:90px;display:flex">${text}</div>`, `<div class="truncate" data-tip="${text}" style="width:90px">${text}</div>`],
  'cut without "…" / below': [`<div data-tip="${text}" style="width:120px;height:30px;overflow:hidden">${text}</div>`, `<div data-tip="${text}" style="width:120px;height:40px;overflow:hidden;display:-webkit-box;-webkit-box-orient:vertical;-webkit-line-clamp:2">${text}</div>`],
  'horizontal scroll': [`<div style="width:200px;overflow-x:auto;white-space:nowrap">${text}</div>`, `<div style="width:200px;overflow-x:auto">${text}</div>`],
  'the window scrolls': ['<div style="height:900px">Tall</div><button aria-label="Hidden" style="position:absolute;opacity:0"></button>', '<div style="position:relative"><div style="height:900px">Tall</div><button aria-label="Hidden" style="position:absolute;opacity:0"></button></div>'],
  'makes the page scroll': ['<div style="height:200px">Above</div><div data-fills="300" style="height:460px">Chat</div>', '<div style="height:200px">Above</div><div data-fills="300" style="height:400px">Chat</div>'],
  'scrolls for a few pixels': ['<div style="height:36px;overflow-y:auto">a<br>b</div>', '<div style="height:40px;overflow-y:auto">a<br>b</div>'],
  'control cut': [`<div style="width:60px;overflow:hidden">${button('Cut', 'width:90px')}</div>`, `<div style="width:90px;overflow:hidden">${button('Whole', 'width:90px')}</div>`],
  'control without a name': ['<button><svg width="16" height="16"></svg></button>', '<button aria-label="Close"><svg width="16" height="16"></svg></button>'],
  'text over text': ['<div style="position:relative;height:40px">Some words<span style="position:absolute;left:10px;top:4px">other words</span></div>', '<div style="position:relative;height:40px">Some words<span style="position:absolute;left:200px;top:4px">other words</span></div>'],
  'texts touch': ['<div style="display:grid;grid-template-columns:auto 1fr;width:300px"><span>Worst</span><span>18 ms</span></div>', '<div style="display:grid;grid-template-columns:auto 1fr;gap:8px;width:300px"><span>Worst</span><span>18 <b>ms</b></span></div>'],
  'text over control': [`<div style="position:relative">${button('Save')}<span style="position:absolute;left:10px;top:8px">hint</span></div>`, '<div style="position:relative;width:120px"><input aria-label="Price" value="12" style="width:120px;padding-right:50px;box-sizing:border-box"><span style="position:absolute;right:8px;top:2px">kWh</span></div>'],
  'control over control': [`<div style="position:relative">${button('Save')}${button('Undo', 'position:absolute;left:12px;top:0')}</div>`, `<div class="row">${button('Save')}${button('Undo')}</div>`],
  'text over another box': ['<div style="height:20px"><p style="margin:0;line-height:20px">Two modules<br>XMP active</p></div><div role="meter" aria-label="In use" style="height:10px;margin-top:4px;background:#111"></div>', '<div style="height:20px"><p style="margin:0;line-height:20px">Two modules, XMP active</p></div><div role="meter" aria-label="In use" style="height:10px;margin-top:4px;background:#111"></div>'],
  'icon over text': ['<div style="position:relative">Words<span style="position:absolute;left:4px;top:2px"><svg class="lucide lucide-x" width="16" height="16"></svg></span></div>', '<div class="row"><svg class="lucide lucide-x" width="16" height="16"></svg>Words</div>'],
  'off center in the row': [`<div class="row">${button('Save')}${button('Undo', 'margin-top:10px')}</div>`, `<div class="row">${button('Save')}${button('Undo')}</div>`],
  'off center in the row / a button beside a box with one line': ['<div class="row" style="align-items:flex-start"><div style="flex:1;border:1px solid #555;padding:10px 12px">npm test</div><button aria-label="Copy" style="height:28px"><svg width="16" height="16"></svg></button></div>', '<div class="row"><div style="flex:1;border:1px solid #555;padding:10px 12px">npm test</div><button aria-label="Copy" style="height:28px"><svg width="16" height="16"></svg></button></div>'],
  'heights differ in the row': [`<div class="row">${button('Save')}${button('Undo', 'height:30px')}</div>`, `<div class="row">${button('Save')}${button('Undo')}</div>`],
  'cut too short': ['<p class="truncate" style="width:60px;overflow:hidden;white-space:nowrap;text-overflow:ellipsis">Devstral Small 2 24B</p>', '<p class="truncate" style="width:130px;overflow:hidden;white-space:nowrap;text-overflow:ellipsis">Devstral Small 2 24B</p>'],
  'cut too short / twins in a list': ['<ul><li class="truncate" style="width:80px;overflow:hidden;white-space:nowrap;text-overflow:ellipsis">Llama 3.2 1B</li><li class="truncate" style="width:80px;overflow:hidden;white-space:nowrap;text-overflow:ellipsis">Llama 3.2 3B</li></ul>', '<ul><li class="truncate" style="width:80px;overflow:hidden;white-space:nowrap;text-overflow:ellipsis">Llama 3.2 1B</li><li class="truncate" style="width:80px;overflow:hidden;white-space:nowrap;text-overflow:ellipsis">Gemma 4 E4B it</li></ul>'],
  'something over a chart': [`<div><canvas width="200" height="100" style="display:block"></canvas></div>${button('5 min', 'display:block;margin-top:-20px')}`, `<div><canvas width="200" height="100" style="display:block"></canvas></div>${button('5 min', 'display:block;margin-top:8px')}`],
  'chart stretched': ['<canvas tabindex="0" aria-label="CPU" width="300" height="80" style="display:block;width:301.6px;height:80px"></canvas>', '<canvas tabindex="0" aria-label="CPU" width="302" height="80" style="display:block;width:301.6px;height:80px"></canvas>'],
  'words of a drawing cut': [drawing(['0.0', 4, 98]), drawing(['0.0', 4, 90])],
  'words of a drawing over others / side by side': [drawing(['5 min', 4, 90], ['4 min', 38, 90]), drawing(['5 min', 4, 90], ['4 min', 60, 90])],
  'words of a drawing over others': [drawing(['0.0', 4, 90], ['now', 8, 92]), drawing(['0.0', 4, 90], ['now', 60, 90])],
  'options in a corner': ['<div style="display:flex;flex-direction:column;width:300px"><div role="radiogroup" class="inline-flex" style="display:inline-flex;border:1px solid #555;padding:2px"><button role="radio">One</button><button role="radio">Two</button></div></div>', '<div role="radiogroup" class="inline-flex" style="display:inline-flex;border:1px solid #555;padding:2px"><button role="radio">One</button><button role="radio">Two</button></div>'],
  'cards out of line': [two('height:120px', 'height:140px'), two('height:120px', 'height:120px')],
  'charts out of line': [charts('a<br>b', 'a'), charts('a', 'a')],
  'titles out of line': [two('height:120px;padding-top:24px', 'height:120px'), two('height:120px', 'height:120px')],
  'numbers out of line': ['<div style="display:grid;grid-template-columns:1fr 1fr;gap:20px"><div class="card">a<br>b<div style="font-size:28px;line-height:32px">1</div></div><div class="card">c<div style="font-size:28px;line-height:32px">2</div></div></div>', '<div style="display:grid;grid-template-columns:1fr 1fr;gap:20px"><div class="card">a<div style="font-size:28px;line-height:32px">1</div></div><div class="card">c<div style="font-size:28px;line-height:32px">2</div></div></div>'],
  'numbers out of line / without cards': ['<div style="display:grid;grid-template-columns:1fr 1fr"><div>a<br>b<div style="font-size:22px;line-height:28px">+1</div></div><div>c<div style="font-size:22px;line-height:28px">+4</div></div></div>', '<div style="display:grid;grid-template-columns:1fr 1fr"><div>a<div style="font-size:22px;line-height:28px">+1</div></div><div>c<div style="font-size:22px;line-height:28px">+4</div></div></div>'],
  'off the edges of the page': ['<div class="max-w-[1480px]" style="padding:0 20px"><div class="card" style="height:80px">a</div><div class="card" style="height:80px;width:300px">b</div></div>', '<div class="max-w-[1480px]" style="padding:0 20px"><div class="card" style="height:80px">a</div><div><div class="card" style="height:80px">b</div></div></div>'],
  'uneven rows in a table': ['<table><tbody><tr><td>a</td></tr><tr><td>b<br>c</td></tr></tbody></table>', '<table><tbody><tr><td>a</td></tr><tr><td>b</td></tr></tbody></table>'],
  'off center in its cell': ['<table><tbody><tr><td style="height:40px"><div style="height:36px">C:</div></td><td>Windows</td></tr></tbody></table>', '<table><tbody><tr><td style="height:40px;padding:12px 8px 0 0">C:</td><td>Windows</td></tr></tbody></table>'],
  'title twice': ['<h2>Same</h2><h2>Same</h2>', '<h2>Same</h2><h2>Other</h2>'],
  'raw text': ['<p aria-label="common.save">Words</p>', '<p aria-label="Save">Words, and file.name</p>'],
  'value in two lines': ['<div style="width:30px">~45 W</div>', '<div style="width:30px;white-space:nowrap">~45 W</div>'],
  'unit in the next line': ['<p style="width:110px">The processor stays at 2.30 GHz here</p>', '<p style="width:110px">The processor stays at 2.30\u00a0GHz here</p>'],
  'last word alone': ['<p style="width:260px;text-wrap:wrap">What was left of an older version of the driver</p>', '<p style="width:260px">What was left of an older version of the driver</p>'],
  'option parted from its hyphen': ['<pre style="width:12ch;white-space:pre-wrap">llama-cli -ngl 27</pre>', '<pre style="width:12ch;white-space:pre-wrap">llama-cli <span style="white-space:nowrap">-ngl</span> 27</pre>'],
  'choice cut': ['<select aria-label="Sensor" style="width:90px;padding:0 20px 0 10px"><option>Another sensor…</option></select>', '<select aria-label="Sensor" style="width:220px;padding:0 20px 0 10px"><option>Another sensor…</option></select>'],
  'button out of line': ['<div class="card"><p>Text</p><button class="bare">Show all</button></div>', '<div class="card"><p>Text</p><button class="bare" style="margin-left:-12px">Show all</button></div>'],
  'button out of line / an icon at the right end': ['<div class="card" style="display:flex;justify-content:space-between"><p>Text</p><button class="bare" aria-label="Copy"><svg width="16" height="16"></svg></button></div>', '<div class="card" style="display:flex;justify-content:space-between"><p>Text</p><button class="bare" aria-label="Copy" style="margin-right:-12px"><svg width="16" height="16"></svg></button></div>'],
  'almost in line': ['<div class="card"><p>First</p><p>Second</p><p style="margin-left:3px">Third</p></div>', '<div class="card"><p>First</p><p>Second</p><p style="margin-left:16px">Third</p></div>'],
  'almost in line / a control near the right margin': [`<div class="card"><div class="row" style="justify-content:space-between;padding-right:3px"><p>Text</p>${button('Save')}</div></div>`, `<div class="card"><div class="row" style="justify-content:space-between"><p>Text</p>${button('Save')}</div></div>`],
  'almost in line / a box near the right margin': ['<div class="card"><div style="margin-right:4px;border:1px solid #555;padding:8px">Words in a box</div></div>', '<div class="card"><div style="border:1px solid #555;padding:8px">Words in a box</div></div>'],
  'almost in line / the first column of a table': ['<div class="card"><h2>Drives</h2><table><tbody><tr><td style="padding:0 12px 0 4px">C:</td><td>Windows</td></tr><tr><td style="padding:0 12px 0 4px">D:</td><td>Games</td></tr></tbody></table></div>', '<div class="card"><h2>Drives</h2><table><tbody><tr><td style="padding:0 12px 0 0">C:</td><td>Windows</td></tr><tr><td style="padding:0 12px 0 0">D:</td><td>Games</td></tr></tbody></table></div>'],
  'almost in line / the second column of a table': ['<div class="card"><div style="padding-left:200px"><p>One</p><p>Two</p><p style="margin-left:3px">Three</p></div><table><tbody><tr><td style="padding:0;width:200px"><button type="button" style="border:0;background:none;padding:0;font:inherit;color:inherit">Q8</button></td><td style="padding:0">40 tok/s</td></tr><tr><td style="padding:0;width:200px"><button type="button" style="border:0;background:none;padding:0;font:inherit;color:inherit">Q6</button></td><td style="padding:0">60 tok/s</td></tr></tbody></table></div>', '<div class="card"><div style="padding-left:200px"><p style="margin-left:3px">Words</p></div><table><tbody><tr><td style="padding:0;width:200px"><button type="button" style="border:0;background:none;padding:0;font:inherit;color:inherit">Q8</button></td><td style="padding:0">40 tok/s</td></tr><tr><td style="padding:0;width:200px"><button type="button" style="border:0;background:none;padding:0;font:inherit;color:inherit">Q6</button></td><td style="padding:0">60 tok/s</td></tr></tbody></table></div>'],
  'almost in line / a label that follows a value': ['<div class="card"><p>First</p><p>Second</p><p style="margin-left:4px">Free now</p></div>', '<div class="card"><p>First</p><p>Second</p><div style="display:flex"><span style="flex:1 1 0"></span><span>Free now</span><span style="flex:199 1 0"></span></div></div>'],
  'almost in line / numbers at the end of a card': ['<div class="card"><h2>Drives</h2><p style="text-align:right;padding-right:7px">12 GB</p></div>', '<div class="card"><h2>Drives</h2><p style="text-align:right">12 GB</p></div>'],
  'almost in line / the path above a drawing': ['<div class="card"><div class="row" style="justify-content:space-between"><span style="padding:0 6px">C:</span><span>871 GB</span></div><div style="height:60px;background:#111"></div></div>', '<div class="card"><div class="row" style="justify-content:space-between"><span>C:</span><span>871 GB</span></div><div style="height:60px;background:#111"></div></div>'],
  'almost in line / inside a part of a card with its own margin': ['<div class="card" style="padding:0"><div style="padding:20px"><h2>Drives</h2><p style="text-align:right;padding-right:4px">12 GB</p></div></div>', '<div class="card" style="padding:0"><div style="padding:20px"><h2>Drives</h2><p style="text-align:right">12 GB</p></div></div>'],
  'narrower because of its scrollbar': [`<div class="card"><p>Text</p><div style="height:60px;overflow-y:auto">${'<div class="row" style="justify-content:space-between"><span>Name</span><span>12</span></div>'.repeat(5)}</div></div>`, `<div class="card"><p>Text</p><div class="aside" style="height:60px">${'<div class="row" style="justify-content:space-between"><span>Name</span><span>12</span></div>'.repeat(5)}</div></div>`],
  'narrower because of its scrollbar / a box of its own': [`<div class="card"><p>Text</p><div style="height:60px;overflow-y:auto;scrollbar-gutter:stable;border:1px solid #555;padding:8px 10px">${'Words<br>'.repeat(10)}</div></div>`, `<div class="card"><p>Text</p><div style="height:60px;overflow-y:auto;scrollbar-gutter:stable;border:1px solid #555;padding:8px 0 8px 10px">${'Words<br>'.repeat(10)}</div></div>`],
  'control over a scrollbar': [`<div style="position:relative;width:300px"><textarea aria-label="Message" style="width:300px;height:80px;box-sizing:border-box;padding:8px 40px 8px 12px;scrollbar-gutter:stable">${'Words\n'.repeat(20)}</textarea>${button('↑', 'position:absolute;right:6px;bottom:8px;height:30px;width:30px')}</div>`, `<style>textarea::-webkit-scrollbar-track { margin-bottom: 44px }</style><div style="position:relative;width:300px"><textarea aria-label="Message" style="width:300px;height:80px;box-sizing:border-box;padding:8px 40px 8px 12px;scrollbar-gutter:stable">${'Words\n'.repeat(20)}</textarea>${button('↑', 'position:absolute;right:6px;bottom:8px;height:30px;width:30px')}</div>`],
  'moves when its scrollbar appears': [`<div class="card"><p>Text</p><div style="height:60px;overflow-y:auto;border:1px solid #555;padding:8px 0 8px 10px">${'Words<br>'.repeat(10)}</div></div>`, `<div class="card"><p>Text</p><div style="height:60px;overflow-y:auto;scrollbar-gutter:stable;border:1px solid #555;padding:8px 0 8px 10px">${'Words<br>'.repeat(10)}</div></div>`],
  'bar outside its card': ['<div class="card" style="padding:8px"><div class="aside">Words</div></div>', '<div class="card"><div class="aside">Words</div></div>'],
  'first lines out of line': ['<div style="display:grid;grid-template-columns:1fr 1fr;gap:20px"><button class="level" style="height:120px">Light</button><button class="level" style="height:120px">Strong<br>with a note</button></div>', '<div style="display:grid;grid-template-columns:1fr 1fr;gap:20px"><button class="level" style="height:120px;display:flex;align-items:start">Light</button><button class="level" style="height:120px;display:flex;align-items:start">Strong<br>with a note</button></div>'],
  'uneven rows in a list': ['<ul><li>a</li><li style="height:36px">b</li><li style="height:39px">c</li><li>d</li></ul>', '<ul><li>a</li><li style="height:36px">b</li><li style="height:36px">c</li><li style="height:56px">d<br>e</li><li>f</li></ul>'],
  'number away from its words': ['<div style="display:grid;gap:16px"><div>FPS</div><div style="font-size:22px">87</div></div>', '<div style="display:grid;gap:2px"><div>FPS</div><div style="font-size:22px">87</div></div>'],
  'unit twice': ['<p>72 °C °C</p>', '<p>72 °C, 80 °C</p>'],
  'tooltip of another kind': ['<button title="Saves the file">Save</button>', '<button data-tip="Saves the file">Save</button>'],
  'loose punctuation': ['<p>One, , two</p>', '<p>One, two… and version 1.2.</p>'],
  'loose punctuation / a period': ['<p>Up to 90% . Repeat the test</p>', '<p>Up to 90%. Repeat it with .NET</p>'],
  'low contrast': ['<p style="color:#555">Dim words</p>', '<p>Clear words</p>'],
}
/** What the rules have to leave alone. A second text goes above the part that scrolls. */
const FINE = {
  'a menu over the page': `<div style="position:relative">${button('Save')}<div class="card" style="position:absolute;top:0;left:0;z-index:5">A menu</div></div>`,
  'labels that end together above their numbers': '<div style="display:grid;grid-template-columns:90px 90px;gap:20px"><div style="display:grid;grid-template-rows:40px 30px"><div style="align-self:end">Tested</div><div>8 of 107</div></div><div style="display:grid;grid-template-rows:40px 30px"><div style="align-self:end">Highest at the same time</div><div>6</div></div></div>',
  'parts of a card, each one with a list of its own': `<div>${[80, 92, 96, 81].map((h) => `<section style="height:${h}px"><h3>Part ${h}</h3><ul><li>One</li><li>Two</li></ul></section>`).join('')}</div>`,
  'rows with a line of badges': '<ul><li>a</li><li style="height:60px">b<br>c</li><li style="height:68px">d <span style="position:absolute;left:300px">None</span><br><span class="badge rounded-full inline-flex">A</span></li><li>e</li></ul>',
  'rows with a button beside two lines, and with one line more of words': `<ul><li>a</li><li style="height:102px;position:relative"><span class="badge rounded-full inline-flex">A</span><br>b<br><br>c${button('Install', 'position:absolute;right:0;top:4px;height:36px')}</li><li style="height:112px"><span class="badge rounded-full inline-flex">A</span><br>d<br>e<br>f</li><li>g</li></ul>`,
  'rows below the edge of a box that scrolls, with more and with fewer lines': '<div style="height:60px;overflow-y:auto;scrollbar-gutter:stable"><ul><li style="height:40px">a</li><li style="height:40px">b</li><li style="height:56px">c<br>d</li><li style="height:66px">e<br>f<br>g</li><li>h</li></ul></div>',
  'a file that the program wrote, with its own lines': '<pre style="white-space:pre-wrap;width:260px;text-wrap:wrap">What was left of an older version of the driver</pre>',
  'words in the middle of their place, and numbers at the end of it': '<div class="card" style="width:200px"><p>One</p><p>Two</p><p style="text-align:center">Some words in the middle here</p><p style="text-align:right">A number of words, all at the end</p></div>',
  'a badge after a name, that happens to end near the margin': '<div class="card" style="width:200px"><div class="row"><span style="width:128px;flex:none">The name</span><span class="badge rounded-full inline-flex" style="box-sizing:border-box;width:18px;padding:0;flex:none">A</span></div><p>Words</p></div>',
  'a lock and its word in the middle of a sentence': '<p><button class="bare" style="display:inline-flex;align-items:baseline;height:auto;border:0;padding:0"><svg width="12" height="12"></svg><span>Admin</span></button> · 12%</p>',
  'a button inside a field': `<div style="position:relative;width:300px"><textarea aria-label="Message" style="width:300px;height:80px;padding-bottom:44px;box-sizing:border-box"></textarea>${button('Send', 'position:absolute;right:6px;bottom:8px;height:30px')}</div>`,
  'a chip with the button that takes it away, beside a field': `<div class="card"><div class="row"><span style="display:inline-flex;align-items:center;height:36px;box-sizing:border-box;border:1px solid #555;background:#30353b;padding:0 4px 0 12px">8081<button class="bare" aria-label="Remove 8081" style="height:28px"><svg width="16" height="16"></svg></button></span><input aria-label="Port" style="width:80px;height:36px;box-sizing:border-box"></div></div>`,
  'the corners of a small drawing, all at the same distance from its edges': '<div style="position:relative;width:128px;height:72px;border:1px solid #555;background:#111"><button aria-label="Left" style="position:absolute;left:6px;top:6px;height:24px;width:40px"></button><button aria-label="Right" style="position:absolute;right:6px;top:6px;height:24px;width:40px"></button></div>',
  'literal text': '<p data-raw>null;</p>',
  'two buttons in one box, at the end of a card': '<div class="card" style="display:flex;align-items:center;justify-content:space-between"><p>Text</p><span style="display:inline-flex;border:1px solid"><button class="bare">Markdown</button><button class="bare">JSON</button></span></div>',
  'a line of words over a progress bar, beside a button': `<div class="row" style="width:176px"><div style="flex:1"><p style="margin:0 0 6px;font-size:12px;line-height:18px">Looking for drivers</p><div role="progressbar" aria-label="Progress" style="height:6px;border-radius:3px;background:#555"></div></div>${button('Cancel')}</div>`,
  'the marks of a list, in the middle of the place of its icons': `<div class="card"><p>Being tested</p><p>First pass</p>${['<span style="width:6px;height:6px;border-radius:99px;background:#999"></span>', '<svg class="lucide" width="16" height="16"></svg>', '<svg class="lucide" width="16" height="16"></svg>'].map((mark) => `<div class="row"><span style="display:flex;align-items:center;justify-content:center;width:16px;height:16px">${mark}</span>Pattern</div>`).join('')}</div>`,
  'a switch beside two lines': `<div class="row"><div>Title <span class="badge">A</span><br>and more<br>${text}</div>${button('On')}</div>`,
  'words that scrolled out of sight, at the edge of the box around': `<div class="card" style="height:92px;overflow:hidden;padding:0 20px"><div class="aside" style="height:60px">${'Words<br>'.repeat(10)}</div></div>`,
  'a screen that opened in the middle': ['<style>main { height: 664px }</style><p>First words</p><div style="height:900px"></div>', button('Tab', 'display:block')],
}

const chart = (left) => `<div style="position:relative;width:300px;height:80px;overflow:hidden"><canvas tabindex="0" aria-label="CPU" aria-describedby="now" width="300" height="80"></canvas><div id="now" style="position:absolute;left:${left}px;top:4px;white-space:nowrap">72 °C at noon</div></div>`
/** Without the program there is no tooltip, and that is exactly what has to be noticed. */
const TIPS = {
  'a tooltip that never appears': ['<button data-tip="Hello">a</button>', '<p>No explanation</p>'],
  'the label of a chart, cut by the box around it': [chart(260), chart(20)],
}

const browser = await launch()
const wrong = []
try {
  const page = await browser.open('about:blank', `window.__ALKALINE__ = {}; window.__KEYS__ = new Set(["common.save"]); ${DRAWN}`, wrong)
  await page.size(1000, 700)
  const see = (html, above = '') =>
    page
      .run(
        (style, body, above) => {
          document.documentElement.innerHTML = `<head><style>${style}</style></head><body>${above}<main>${body}</main></body>`
          document.querySelector('main').scrollTop = 45
          for (const c of document.querySelectorAll('[data-write]')) {
            const pen = c.getContext('2d')
            pen.font = '14px sans-serif'
            pen.textBaseline = 'middle'
            for (const [words, x, y] of JSON.parse(c.dataset.write)) pen.fillText(words, x, y)
          }
        },
        STYLE,
        html,
        above,
      )
      .then(() => page.run(measure))
      .then((r) => r.problems)
  for (const [name, [bad, good]] of Object.entries(CASES)) {
    // The same rule can have more than one case.
    const rule = name.split(' / ')[0]
    const found = await see(bad)
    if (!found.some((p) => p.rule === rule)) wrong.push(`"${name}" doesn't see its problem. It saw: ${JSON.stringify(found)}`)
    const none = await see(good)
    if (none.length) wrong.push(`"${name}" finds a problem where there is none: ${JSON.stringify(none)}`)
  }
  for (const [name, html] of Object.entries(FINE)) {
    const none = await see(...[html].flat())
    if (none.length) wrong.push(`${name} isn't a problem: ${JSON.stringify(none)}`)
  }
  for (const [name, [bad, good]] of Object.entries(TIPS)) {
    await see(bad)
    if (!(await page.run(tooltips)).problems.length) wrong.push(`${name} went unnoticed`)
    await see(good)
    const none = (await page.run(tooltips)).problems
    if (none.length) wrong.push(`${name}: a problem where there is none: ${JSON.stringify(none)}`)
  }
} finally {
  await browser.close()
}
for (const w of wrong) console.log(w)
console.log(wrong.length ? `${wrong.length} wrong` : `${new Set(Object.keys(CASES).map((k) => k.split(' / ')[0])).size} rules see their problem and leave the rest alone`)
process.exit(wrong.length ? 1 : 0)
