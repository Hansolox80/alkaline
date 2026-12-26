import { langStore, t } from '@/i18n'
import { scoreLabel, bySeverity } from '@/modules/overview/audit'
import type { Report } from '@/types/ipc'
import { blocks, madeAt, ok, type Block } from './data'

const esc = (s: string) => s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`)
const cell = (v: string | null | undefined) => (v ? esc(v) : `<i>${esc(t('common.notReported'))}</i>`)

const CSS = `
:root{color-scheme:dark;--bg:#1a1d20;--card:#23272c;--line:rgba(255,255,255,.08);--ink:#f3f5f7;--mute:#98a0a9;--ok:#a5c0b2;--warn:#c9b48c;--crit:#cc8f94}
@media (prefers-color-scheme:light){:root{color-scheme:light;--bg:#f4f5f7;--card:#fff;--line:#e2e5e9;--ink:#181b1f;--mute:#5b636d;--ok:#3f6b57;--warn:#735f36;--crit:#9c4b52}}
*{box-sizing:border-box}
body{margin:0;background:var(--bg);color:var(--ink);font:14px/1.5 Inter,"Segoe UI Variable Text","Segoe UI",system-ui,sans-serif;font-variant-numeric:tabular-nums}
main{max-width:1040px;margin:0 auto;padding:40px 24px 64px}
header{display:flex;align-items:center;gap:14px;margin-bottom:28px}
header h1{font-size:24px;margin:0;line-height:1.2;font-weight:600}
header p{margin:2px 0 0;color:var(--mute)}
section{background:var(--card);border:1px solid var(--line);border-radius:12px;padding:20px;margin-bottom:16px;break-inside:avoid;overflow-x:auto}
h2{font-size:15px;font-weight:600;margin:0 0 12px}
dl{margin:0;display:grid;grid-template-columns:repeat(auto-fit,minmax(340px,1fr));column-gap:40px}
dl div{display:flex;justify-content:space-between;gap:24px;padding:7px 0;border-bottom:1px solid var(--line)}
dt{color:var(--mute);flex:none}dd{margin:0;text-align:right}
table{width:100%;border-collapse:collapse;font-size:13px}
th{text-align:left;font-weight:500;color:var(--mute);padding:6px 16px 6px 0;border-bottom:1px solid var(--line);white-space:nowrap}
td{padding:7px 16px 7px 0;border-bottom:1px solid var(--line);vertical-align:top}
tr:last-child td,dl div:last-child{border-bottom:0}
i{color:var(--mute);font-style:normal}
.score{margin-left:auto;text-align:right}.score b{display:block;font-size:30px;line-height:1;font-weight:600}
.critical b{color:var(--crit)}.warn b{color:var(--warn)}.ok b{color:var(--ok)}
ul{list-style:none;margin:0;padding:0}li{padding:8px 0;border-bottom:1px solid var(--line)}li:last-child{border:0}li b{font-weight:600}li span{color:var(--mute);display:block;font-size:13px}
footer{color:var(--mute);font-size:12.5px;margin-top:24px}
@media print{body{background:#fff}section{box-shadow:none}}
`

export const LOGO =
  '<svg width="34" height="34" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round" stroke-linecap="round"><rect x="2.5" y="2.5" width="19" height="19" rx="4.5"/><path d="M12 6.9 17.1 12 12 17.1 6.9 12Z"/><path d="m4 4 5.4 5.4M20 4l-5.4 5.4M4 20l5.4-5.4M20 20l-5.4-5.4"/></svg>'

function block(b: Block): string {
  let body = ''
  if (b.error) body = `<i>${esc(b.error)}</i>`
  if (b.rows) body = `<dl>${b.rows.map(([k, v]) => `<div><dt>${esc(k)}</dt><dd>${cell(v)}</dd></div>`).join('')}</dl>`
  if (b.table) {
    const head = b.table.head.map((h) => `<th scope="col">${esc(h)}</th>`).join('')
    const rows = b.table.body.map((r) => `<tr>${r.map((c) => `<td>${cell(c)}</td>`).join('')}</tr>`).join('')
    body = `<table><thead><tr>${head}</tr></thead><tbody>${rows}</tbody></table>`
  }
  return `<section><h2>${esc(b.title)}</h2>${body}</section>`
}

/** Single page, without scripts or external resources. Every text that comes from the system goes through `esc`. */
export function toHtml(r: Report): string {
  const audit = ok(r.audit)
  const score = audit ? `<div class="score"><b>${audit.partial ? '—' : audit.score}</b>${esc(audit.partial ? t('audit.partial') : scoreLabel(audit.score))}</div>` : ''
  const findings = audit
    ? `<section><h2>${esc(t('audit.title'))}</h2><ul>${bySeverity(audit.findings)
        .map((f) => `<li class="${f.severity}"><b>${esc(f.title)}</b><span>${esc(f.summary)}</span></li>`)
        .join('')}</ul></section>`
    : ''
  const made = [
    r.anonymized && `${t('export.masked')}.`,
    t(r.elevated ? 'export.madeBy' : 'export.madeByStandard', { brand: r.brand.display }),
    t('export.moment'),
  ].filter((x) => x !== false)
  return `<!doctype html>
<html lang="${langStore.get()}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>${esc(t('export.pageTitle'))}</title><style>${CSS}</style></head>
<body><main><header>${LOGO}<div><h1>${esc(r.brand.display)}</h1><p>${esc(t('export.pageSubtitle'))} · ${esc(madeAt(r))}</p></div>${score}</header>
${findings}${blocks(r).map(block).join('\n')}
<footer>${esc(made.join(' '))}</footer>
</main></body></html>`
}
