import { Braces, FileText, Image as ImageIcon } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { Button, Card, ErrorNote, Loading, Note, Page, SettingRow, Toggle } from '@/components/ui'
import { stamp } from '@/lib/format'
import { api, errorText, useApi } from '@/lib/ipc'
import { toast } from '@/lib/toast'
import { drawCard } from './card'
import { toHtml } from './html'

type Ext = 'html' | 'json' | 'png'

export default function Export() {
  const [anonymize, setAnonymize] = useState(false)
  const [busy, setBusy] = useState<Ext | null>(null)
  const q = useApi('export.report', { anonymize })
  const canvas = useRef<HTMLCanvasElement>(null)
  const report = q.data?.anonymized === anonymize ? q.data : undefined

  useEffect(() => {
    if (report && canvas.current) void drawCard(canvas.current, report)
  }, [report])

  const save = async (ext: Ext) => {
    setBusy(ext)
    try {
      // Busca de novo para o arquivo sair com as leituras do momento.
      const r = await api('export.report', { anonymize })
      let data: string
      if (ext === 'html') data = toHtml(r)
      else if (ext === 'json') data = JSON.stringify(r, null, 2)
      else {
        const c = document.createElement('canvas')
        await drawCard(c, r)
        data = c.toDataURL('image/png').split(',')[1]!
      }
      const { path } = await api('export.save', { ext, name: `alkaline_${stamp(r.generatedMs)}${anonymize ? '_anonimo' : ''}`, data })
      if (path) toast.ok('Arquivo salvo', { label: 'Mostrar na pasta', run: () => void api('app.reveal', { target: path }) })
    } catch (e) {
      toast.error(errorText(e))
    }
    setBusy(null)
  }

  return (
    <Page title="Exportar" subtitle="Relatório completo do PC, gerado e salvo só neste computador">
      <Card>
        <SettingRow title="Modo anonimizado para suporte" hint="Mascara números de série, endereços de rede, nome do PC e nome de usuário.">
          <Toggle label="Modo anonimizado para suporte" checked={anonymize} onChange={setAnonymize} />
        </SettingRow>
      </Card>
      <div className="grid items-start gap-5 lg:grid-cols-[1fr_300px]">
        <Card title="Prévia do cartão">
          {report ? (
            <canvas ref={canvas} role="img" aria-label="Cartão com o resumo do PC" className="w-full rounded-lg border border-line" />
          ) : q.error ? (
            <ErrorNote error={q.error} onRetry={() => void q.refresh()} />
          ) : (
            <Loading text="Reunindo os dados" />
          )}
        </Card>
        <Card title="Salvar como">
          <div className="flex flex-col gap-2.5">
            <Button icon={FileText} variant="primary" busy={busy === 'html'} disabled={!report} onClick={() => void save('html')}>
              Relatório HTML
            </Button>
            <Button icon={ImageIcon} busy={busy === 'png'} disabled={!report} onClick={() => void save('png')}>
              Cartão PNG
            </Button>
            <Button icon={Braces} busy={busy === 'json'} disabled={!report} onClick={() => void save('json')}>
              Dados em JSON
            </Button>
          </div>
          <p className="mt-4 text-[13px] text-mute">O HTML abre em qualquer navegador e pode ser impresso. O JSON traz todos os dados brutos.</p>
          {!anonymize && (
            <div className="mt-4">
              <Note>Vai enviar para outra pessoa? Ligue o modo anonimizado.</Note>
            </div>
          )}
        </Card>
      </div>
    </Page>
  )
}
