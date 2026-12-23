import type { BiosInfo } from '@/types/ipc'

export type TopicId = 'before' | 'xmp' | 'rebar' | 'power' | 'undervolt'

export interface Topic {
  id: TopicId
  title: string
  /** Uma frase: o que é e o que muda. */
  what: string
  gain: string
  steps: string[]
  /** Cuidados e o que fazer se der errado. */
  care: string[]
  /** Como conferir dentro do alkaline. */
  check?: { text: string; label: string; tab: string }
  links?: { label: string; url: string }[]
}

/** Raptor Lake de mesa (13ª e 14ª geração), os modelos afetados pela instabilidade de tensão. */
export const isRaptorDesktop = (d: BiosInfo) => d.maker === 'intel' && !d.notebook && d.family === 6 && (d.model === 0xb7 || d.model === 0xbf)

export function topics(d: BiosInfo): Topic[] {
  const amd = d.maker === 'amd'
  return [
    {
      id: 'before',
      title: 'Antes de mexer',
      what: 'A BIOS (ou UEFI) é o programa da placa-mãe que liga o PC. O que muda nela vale antes do Windows, por isso o alkaline explica, mas não altera nada lá.',
      gain: 'Cinco minutos de preparo evitam quase todos os sustos.',
      steps: [
        'Se a criptografia do dispositivo (BitLocker) estiver ativa, tenha a chave de recuperação em mãos. O Windows pode pedi-la depois de uma mudança na BIOS.',
        'Fotografe com o celular cada tela antes de mudar algo.',
        'Mude uma opção por vez, salve com F10 e teste antes da próxima.',
        'Use a versão de BIOS do site do fabricante, para o modelo exato do seu PC. Nunca desligue o PC durante a atualização.',
      ],
      care: [
        d.notebook
          ? 'Se o notebook não ligar mais, desconecte a tomada e segure o botão de ligar por 30 segundos. Na maioria dos modelos isso restaura o básico.'
          : 'Se o PC não ligar mais, use o Clear CMOS (limpar a BIOS) descrito no manual da placa-mãe. Ele volta tudo ao padrão.',
        'A opção "Load Optimized Defaults" desfaz tudo de uma vez.',
      ],
      links: [{ label: 'Encontrar minha chave do BitLocker', url: 'https://account.microsoft.com/devices/recoverykey' }],
    },
    {
      id: 'xmp',
      title: 'XMP e EXPO',
      what: 'A memória sai da caixa em uma velocidade básica. XMP (Intel) e EXPO (AMD) são perfis gravados nos pentes que ativam a velocidade anunciada na embalagem.',
      gain: 'É o ajuste com mais retorno em um PC de mesa: melhora o 1% low e a fluidez, principalmente em jogos limitados pela CPU.',
      steps: [
        'Na BIOS, procure XMP, EXPO, DOCP (ASUS) ou A-XMP (MSI). Costuma ficar na primeira tela ou no menu de overclock.',
        'Escolha o Perfil 1, salve e saia.',
        'Espere: em PCs com DDR5, a primeira partida pode ficar vários minutos com a tela preta enquanto a placa-mãe ajusta a memória.',
      ],
      care: [
        ...(d.notebook ? ['Em notebooks a velocidade quase sempre é definida pelo fabricante e essa opção não existe. Isso é normal.'] : []),
        'Se o PC não ligar, a maioria das placas volta sozinha ao padrão depois de algumas tentativas.',
        'Se aparecerem travamentos, use o Perfil 2 ou uma velocidade um degrau abaixo.',
        'Para a Intel e a AMD, passar da velocidade oficial do processador conta como overclock e pode ficar fora da garantia dele.',
      ],
      check: { text: 'Depois de ativar, faça uma volta completa do teste de RAM.', label: 'Testar a RAM', tab: 'bench.ram' },
    },
    {
      id: 'rebar',
      title: 'Resizable BAR',
      what: 'Deixa a CPU acessar toda a memória da placa de vídeo de uma vez, em vez de janelas de 256 MB. Na AMD, o nome comercial é Smart Access Memory.',
      gain: 'De poucos por cento a cerca de 12% nos jogos que aproveitam. Alguns não ganham nada, e placas Intel Arc dependem dele para render bem.',
      steps: [
        'Confira se a placa é compatível: GeForce RTX 30 ou mais nova, Radeon RX 6000 ou mais nova, ou Intel Arc.',
        'Na BIOS, ative Above 4G Decoding e depois Re-Size BAR Support.',
        'Desative o CSM (modo legado), se ele estiver ligado.',
        'Salve, volte ao Windows e atualize o driver da placa de vídeo.',
      ],
      care: [
        d.uefi === false
          ? 'Atenção: o seu Windows foi instalado no modo legado. Se você desativar o CSM agora, ele não vai iniciar. Antes, converta o disco com a ferramenta MBR2GPT, da Microsoft.'
          : d.uefi
            ? 'O seu Windows já usa o modo UEFI, então desativar o CSM não impede a partida.'
            : 'Só desative o CSM se o Windows foi instalado em modo UEFI.',
        ...(d.notebook ? ['Em notebooks a opção costuma não aparecer: o fabricante já entrega ligada ou o modelo não tem suporte.'] : []),
      ],
      check: { text: 'A tela Placa de vídeo mostra se o recurso está ativo.', label: 'Ver a placa de vídeo', tab: 'hw.gpu' },
      ...(d.uefi === false ? { links: [{ label: 'MBR2GPT na documentação da Microsoft', url: 'https://learn.microsoft.com/windows/deployment/mbr-to-gpt' }] } : {}),
    },
    amd
      ? {
          id: 'power',
          title: 'PBO e Curve Optimizer',
          what: 'O Precision Boost Overdrive (PBO) deixa o Ryzen usar mais energia para manter clocks altos. O Curve Optimizer reduz a tensão de cada núcleo, o que abre espaço para clocks maiores com o mesmo calor.',
          gain: 'Em jogos o ganho costuma ser pequeno. O que mais compensa é o Curve Optimizer negativo: menos calor com o mesmo desempenho ou um pouco mais.',
          steps: [
            'Na BIOS, abra o menu AMD Overclocking ou Precision Boost Overdrive e escolha Advanced.',
            'Deixe os limites (PPT, TDC e EDC) no automático.',
            'Em Curve Optimizer, escolha All Cores, sinal Negative e valor 10.',
            'Teste. Se ficar estável, aumente de 5 em 5. Quando surgir um erro, volte 5 ou mais.',
          ],
          care: [
            'O travamento típico do Curve Optimizer acontece com o PC quase parado, não em carga máxima. Use o PC normalmente por alguns dias antes de confiar no valor.',
            'Nos Ryzen 5000 com sufixo X3D, a AMD bloqueia o PBO.',
            'O PBO e o Curve Optimizer contam como overclock e podem ficar fora da garantia.',
          ],
          check: { text: 'Compare antes e depois com um snapshot e confirme com o teste de estabilidade.', label: 'Testar a estabilidade', tab: 'bench.stability' },
        }
      : {
          id: 'power',
          title: 'PBO e limites de energia',
          what: 'PBO é um recurso dos processadores AMD Ryzen. Nos Intel, o equivalente são os limites PL1 (uso contínuo) e PL2 (picos): eles definem quantos watts a CPU pode gastar.',
          gain: 'Muitas placas-mãe de mesa liberam mais energia do que a Intel recomenda. Voltar ao valor recomendado baixa bastante a temperatura e quase não muda o FPS.',
          steps: [
            'Na BIOS, procure Intel Default Settings (ou Intel Baseline) e escolha esse perfil.',
            'Se não houver, procure Long Duration Power Limit (PL1) e Short Duration Power Limit (PL2) e use os valores da ficha do processador no site da Intel.',
            'Salve e repita o mesmo jogo ou benchmark para comparar.',
          ],
          care: [
            ...(d.notebook ? ['Em notebooks esses limites são definidos pelo fabricante. Use o Modo Eco ou os perfis de energia do próprio fabricante.'] : []),
            'Não suba PL1 e PL2 sem conferir a temperatura e o VRM da placa-mãe.',
          ],
          check: { text: 'A tela Throttling mostra se a CPU está sendo limitada por energia ou temperatura.', label: 'Ver o throttling', tab: 'hw.throttling' },
        },
    {
      id: 'undervolt',
      title: 'Undervolt seguro',
      what: 'Undervolt é usar menos tensão para o mesmo clock. O chip esquenta e consome menos e, como para de bater no limite térmico, às vezes até rende mais.',
      gain: 'Na placa de vídeo é onde mais compensa: é comum cair dezenas de watts sem perder FPS. Não há risco de queimar por falta de tensão; o pior caso é travar.',
      steps: [
        'Placa NVIDIA: no MSI Afterburner, abra a curva com Ctrl + F, suba o ponto de uma tensão menor (por exemplo, 900 mV) até o clock que a placa já atinge hoje e clique em aplicar.',
        'Placa AMD: no Adrenalin, abra Desempenho, Ajuste, Personalizado e baixe a tensão de 25 em 25 mV.',
        amd ? 'CPU AMD: o Curve Optimizer negativo é o undervolt. Veja o item acima.' : 'CPU Intel: procure Voltage Offset ou Adaptive Voltage na BIOS e desça de 25 em 25 mV.',
        'A cada passo, rode o stress test por 10 minutos e jogue um pouco. Ao primeiro erro, volte um passo e fique ali.',
      ],
      care: [
        ...(amd ? [] : ['Da 12ª geração em diante, a Intel bloqueia a mudança de tensão por programas (Undervolt Protection). Ela só é possível na BIOS, em processadores com final K ou X e placa-mãe com chipset Z ou X.']),
        ...(d.notebook ? ['Muitos notebooks bloqueiam a tensão da CPU por segurança. A placa de vídeo costuma continuar liberada.'] : []),
        'Sinais de tensão baixa demais: tela azul, reinício sem aviso, travamento de driver e erros WHEA.',
        'Quer o mesmo efeito sem risco? Limite a energia da placa de vídeo pelo alkaline.',
      ],
      check: { text: 'O limite da placa de vídeo reduz calor sem mexer em tensão.', label: 'Abrir o limite da GPU', tab: 'bench.tuning' },
    },
  ]
}
