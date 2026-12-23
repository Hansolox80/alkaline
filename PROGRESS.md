# PROGRESS — diário do alkaline

## Ambiente

| | Contêiner de build | PC de validação |
|---|---|---|
| Sistema | Ubuntu 24.04 (compilação cruzada) | Windows 11 Home SL 26H2, build 26300 |
| Rust | 1.97.0 + alvo `x86_64-pc-windows-msvc` via `lld-link` | 1.99.1 msvc |
| Node | 22.24 | 22.23 |
| SDK do Windows | 10.0.26100 (NuGet oficial) | 10.0.26100 + Build Tools 2022 |
| .NET SDK | 8.0 (compila o sidecar net472) | não instalado (só runtimes) |
| WebView2 | não há (UI testada no Chrome contra o backend real no Wine) | 159.0 |
| Hardware | virtual | i7-11800H, RTX 3060 Laptop, Intel UHD, 2×8 GB DDR4-3200, 165 Hz |

Limitações conhecidas do ambiente: sem hardware AMD, sem driver PawnIO e sem controladora RGB para validar esses caminhos.

## Onda 1 — Fundação, design system e telemetria base

**Implementado**
- Um comando IPC tipado (`api`) com contrato conferido por teste, modo `--cli` e ponte de desenvolvimento (`--devbridge`).
- Design system próprio (claro e escuro), paleta de comandos, bandeja com a janela destruída, instância única e elevação preservando a aba.
- Provedores de sensores: Windows (NT/PDH), NVML/NVAPI, ADL, D3DKMT, WMI de fabricante, bateria e sidecar com LibreHardwareMonitor.
- Visão geral com auditoria, sistema, PCIe/USB, sensores, placa de vídeo, discos, energia e exportação (HTML, JSON e cartão PNG, com modo anonimizado).

**Validado no Alienware m15 R6**: 116 MB de RAM com a janela aberta (meta 120) e 3,6 MB na bandeja (meta 25).

**Bugs corrigidos na revisão**: leitura da NVIDIA acordava a GPU em repouso; `CoInitialize` fora da thread de COM; animações CSS contínuas gastavam CPU com a janela parada; WebView2 criava um processo de GPU de 60 MB sem necessidade.

## Onda 2 — Diagnóstico, Caixa-Preta, rede e periféricos

**Implementado**: Caixa-Preta de 15 minutos com detecção de queda, Raio-X de throttling, tradutor de falhas, latência de drivers (ETW com Admin e medição própria sem Admin), uso por programa, origem do lag, bufferbloat, banda por programa, ping, aparelhos na rede, monitor, mouse, teclado, controle e áudio.

**Validado no Alienware**: 31 consultas conferidas contra o contrato e contra as ferramentas do Windows. Oito diferenças encontradas e corrigidas (servidores de ping, limites de energia da GPU em notebook, segundo roteador na origem do lag, nomes de drivers, entre outras).

## Onda 3 — Stress, benchmarks e snapshots

**Implementado**
- Stress de CPU (AVX2, SSE2, inteiros e misto, com cada conta conferida) e de GPU (shader pesado em janela própria), com corte térmico obrigatório decidido no backend.
- Verificador de estabilidade com histórico de aprovado ou reprovado; teste de RAM com os padrões clássicos e Vigia WHEA.
- Seis benchmarks: path tracing, cena 3D própria, física de partículas, memória e carregamento, disco sem cache e IA local.
- Snapshots com nome e comparador lado a lado, com diferença absoluta e percentual.

**Bugs corrigidos na revisão**: leitura de RAM medida com prefetch ligado dava valores otimistas; atrito da física segurava blocos no ar; imagem de um benchmark aparecia na aba de outro; teclado cortado e auditoria espremida em janelas de 1040 px; notas de temperatura diferentes por menos de 1,5 °C apareciam como mudança.

**Validado no Alienware**: 41 consultas conferidas contra o contrato. Janela aberta com 121,7 MB e 0,20% de CPU; bandeja com 5,2 MB e 0,03%. As cenas 3D rodaram na RTX 3060 (Baixa 555 FPS, Alta 160, Ultra 58,7) e o stress mostrou o limite de energia da placa. O PC estava compilando outros projetos, então os números de memória e disco precisam ser refeitos com ele ocioso.

**Corrigido depois da validação**: o corte térmico da GPU passou a olhar também o ponto mais quente do chip; sem sensor de temperatura a tela avisa que o corte não age e o teste dura no máximo 2 minutos; a física ficou mais curta (levava 75 s); o snapshot espera o PC esfriar antes de medir o repouso; a lista de snapshots só mostra colunas com dados.

## Onda 4 — Jogos, overlay e automação

**Implementado**
- FPS estimado: base local com 87 jogos, 183 GPUs e 276 CPUs, com faixa provável, quem limita, falta de VRAM e simulação de upgrade. Consulta ao HowManyFPS só com chave da pessoa e por clique.
- Medidor de FPS próprio por ETW (DXGI, Direct3D 9 e kernel), sem injetar nada no jogo. Exige Admin.
- Detector de gargalo ao vivo e em sessão, com a thread mais ocupada do jogo, histórico e diagnóstico em texto.
- Overlay nativo (janela em camadas, sem receber cliques) com quatro cantos, três tamanhos, opacidade e atalho Ctrl + Shift + O.
- Perfis automáticos: plano de energia, overlay e programas fechados durante o jogo, com devolução no fim e após queda do app.
- Jogos e saves: nove lojas, tamanho real no disco, pastas de save com a origem de cada uma e limpeza só de itens que o jogo recria.

**Bugs corrigidos na revisão**: em PCs com o Alto Desempenho oculto, cada partida criava mais uma cópia do plano (agora a cópia é única e some ao desfazer); saves dentro da pasta da produtora não eram achados; "Procurar de novo" não media os jogos outra vez; a prévia do overlay mostrava o dobro do tamanho; o controle deslizante tinha um ponto claro na ponta.

## Onda 5 — Manutenção reversível e controle térmico

**Implementado**
- Otimizador do Windows com seis ajustes, programas em segundo plano por consumo real de RAM e ponto de restauração em 1 clique. "Restaurar" lista cada alteração e desfaz uma ou todas.
- Inicialização: Registro, pastas, tarefas agendadas e apps da Loja no mesmo lugar, com impacto medido pelo próprio Windows. Usa o mesmo interruptor do Gerenciador de Tarefas.
- USB e COM: dispositivos ausentes agrupados por aparelho e números COM presos.
- Limpador (shaders, temporários, dumps, Windows Update, Lixeira) que mostra o tamanho antes e preserva o que está em uso; mapa de disco lendo a pasta uma vez, com arquivos repetidos por hard link contados uma vez só.
- Power Limit em watts, ou por clock quando o notebook não aceita watts; curvas de ventoinha com editor, fonte por sensor, curva mista e histerese; Modo Eco com atalho na bandeja; guia de BIOS com base no processador, na memória e na placa-mãe detectados.
- Assistente de PC novo e opção de abrir com o Windows (normal ou em modo completo).

**Proteção das ventoinhas**: a partir de 95 °C na CPU ou 90 °C na GPU a rotação vai a 100%; sem leitura de temperatura por 5 s o controle volta ao automático. Um segundo processo vigia o app: se ele cair, as ventoinhas voltam ao automático na hora.

**Validado no Alienware (parte 1)**: ligar e desfazer deixou o Registro idêntico ao original. Janela com 116,8 MB e 0,27% de CPU. A validação mostrou, e já foi corrigido: mapa de disco somando 60 GB a mais por causa de hard links, nomes internos na Inicialização, uma tarefa oculta que faltava, aparelhos USB divididos em várias linhas e componentes do Windows listados como programas.

**Validado no Alienware (parte 2)**: 67 comandos com o contrato certo, Windows idêntico depois de desfazer, 80,9 MB em repouso e 117,6 MB depois de visitar todas as telas, entre 0,23% e 0,27% de CPU. Corrigido a partir dela: aparelhos USB sem nome, blocos do mapa de disco, textos que se contradiziam e um piso seguro no limite da GPU.

**Corrigido na revisão**: o painel criava um dispositivo Direct3D só para montar a auditoria, o que carregava o driver da Intel no processo; a data da BIOS aparecia no formato americano; o teste da thread mais ocupada dependia de sorte com os núcleos cheios.

## Onda 6 — Ecossistema, auditoria e empacotamento

**Implementado**
- Central de Drivers: versão instalada de GPU, chipset, rede e áudio, comparação com as páginas oficiais só depois de um clique, dispositivos com erro explicados e busca de drivers pelo Windows Update.
- RGB por OpenRGB (protocolo 0 a 5), Corsair iCUE (biblioteca oficial carregada em runtime) e Razer Chroma (serviço local). Cada componente, ou cada zona dele, tem efeito, cor, brilho e velocidade. Predefinições podem ser escolhidas em um perfil de jogo.
- Painel remoto (desligado por padrão): página para o celular com leituras ao vivo, aberta por QR Code, só de leitura e só para a mesma rede. Trocar o código desconecta os aparelhos. A regra do firewall é criada com um clique e aparece em "Restaurar".
- Display externo: uma linha de JSON por segundo na porta COM, com reconexão quando o cabo volta.
- Mini-widget: janela nativa translúcida com CPU, GPU, RAM e rede. Arrasta, encosta nas bordas, some em tela cheia e continua com o app só na bandeja.

**Devolução das luzes**: o estado anterior é gravado em disco antes da primeira cor. Desligar, sair ou reabrir depois de uma queda devolve exatamente as cores de antes, zona por zona.

**Validado**
- OpenRGB 1.1 compilado do código oficial, com três componentes de teste dele: cor fixa, cor por zona, arco-íris a 25 quadros por segundo, conector ARGB com outro número de LEDs, queda do servidor, queda do alkaline e perfil de jogo. As cores finais ficaram iguais às iniciais em todos os casos.
- iCUE e Chroma: só a sequência de chamadas, contra substitutos escritos a partir da documentação oficial. A biblioteca da Corsair carrega e responde que o iCUE não está aberto. **Falta validar com hardware Corsair e Razer.**
- Painel remoto no Chrome com tela de celular, nos dois temas e deitado; QR Code lido por um leitor independente a partir da tela. Código errado, código trocado, porta ocupada e desligamento conferidos com um cliente WebSocket.
- Porta serial com um cabo virtual: envio, retirada do cabo, volta e desligamento. **Falta validar com um display de verdade.**

**Corrigido**: mudar o número de LEDs de um conector fazia a devolução perder as cores antigas; as datas dos drivers caíam um dia antes no fuso do Brasil.

### Auditoria das 32 funcionalidades

**O que foi feito**
- Vazamentos na interface: 12 voltas pelas 48 telas, contando timers, listeners, observadores, áudio e microfone. Nada sobra ao sair de uma tela e a memória do JavaScript estabiliza em 5,7 MB.
- Vazamentos no backend: todas as leituras repetidas e 16 recursos ligados e desligados várias vezes, contando handles e threads. Nenhum crescimento. Os dois testes ficaram no projeto (`cargo test -- --ignored`).
- Arquivos corrompidos: 17 arquivos de dados com 8 tipos de defeito (vazio, cortado, binário, tipo trocado...). Todos os comandos responderam, sem queda.
- Cliques e textos ao acaso: 3.888 ações nas 48 telas, com semente fixa para repetir.
- As 48 telas conferidas nos dois temas, com e sem resultado.
- Releitura de tudo que mexe em hardware, no Windows ou apaga arquivos.

**Bugs corrigidos**
- O corte térmico tratava uma telemetria travada como temperatura estável. Agora só leitura nova conta como sensor vivo, em cada parte.
- O Modo Eco falhava inteiro se uma placa de vídeo recusasse o limite; perfis de jogo podiam não devolver tudo depois de uma queda ou se fossem desligados com o jogo aberto.
- Uma falha no controle das ventoinhas agora sempre devolve o automático.
- Duas gravações seguidas do mesmo arquivo podiam se atropelar; um antivírus segurando o arquivo fazia a gravação falhar.
- Histórico de restauração ilegível era tratado como vazio. Agora ele é guardado à parte e, se não puder ser aberto, nada é alterado no Windows.
- Falhas internas eram silenciosas. Agora vão para `erros.log` (só neste PC) e a tela em uso avisa.
- Botões de copiar sem aviso de erro; aviso de Admin para quem já era Admin; pasta temporária recém-criada por um instalador podia ser apagada.
- Fases do teste de bufferbloat sem nome no gráfico; título da auditoria cortado em janelas menores.

### Empacotamento

**Implementado**
- `scripts/build-release.ps1` gera de uma vez o portátil (.zip) e o instalador (.exe), com as somas SHA-256. Roda no Windows PowerShell 5.1 e no PowerShell 7 do Linux. Com o SDK do .NET ele compila e inclui os sensores profundos; sem ele o app sai completo, só com os provedores nativos.
- Instalador de um clique: sem páginas, sem Admin, só para a pessoa atual, e abre o app no fim. Em uma atualização, a versão aberta fecha do jeito certo, os ajustes continuam valendo e um atalho apagado não volta.
- Remoção: desfaz sempre o que depende do app (iniciar com o Windows, regra do firewall, perfis, Modo Eco, limite da GPU) e, se a pessoa quiser, todos os ajustes do Windows. O que não puder ser desfeito é mostrado antes, e nesse caso o histórico fica guardado.
- WebView2 ausente em alguns Windows 10: o app baixa o instalador oficial, confere a assinatura da Microsoft e só então o executa.
- Licenças de todos os componentes em `LICENCAS.txt`.

**Validado no Wine**: instalação, atualização com o app aberto, remoção com janela e em silêncio. Registro, atalhos, arquivos e ajustes voltaram ao que eram antes.

**Validado no Alienware (os arquivos de entrega)**
- O Defender não acusou nada no instalador nem no portátil, e as respostas de 73 comandos bateram com o contrato.
- Janela aberta: 77 MB e 0,2% de CPU ao abrir; 110 MB depois de três voltas pelas 48 telas, sem crescimento de handles nem de objetos gráficos. Bandeja: 6 MB e 0,05% de CPU.
- Instalação e remoção em silêncio: arquivos, Registro, atalhos e inicialização ficaram iguais aos de antes.
- 36 pacotes de driver lidos, 4 dispositivos com problema encontrados, mini-widget nos três tamanhos.

**Validado no Alienware (modo completo, com `scripts/hw/admin.mjs`)**
- Temperaturas e ventoinhas do firmware da Alienware: a rotação sobe no teste (CPU de 2310 para 3316 rpm, GPU de 2583 para 3512) e volta ao automático.
- FPS: 134,9 medidos contra 135,9 entregues pelo programa de teste; 1% low de 36,0 contra 34,3.
- Latência por driver, disco por programa (31,9 MB/s vistos em uma gravação de 32), saúde dos SSDs, lista de falhas e limpeza.
- Agendamento de GPU e Modo Eco ligados e desfeitos, com o Windows idêntico no fim. Nenhum processo, sessão ou arquivo sobrou.

**Validado no Alienware (com internet de verdade)**
- Central de Drivers em 32 s: versões instaladas, versão mais nova da NVIDIA e páginas da Dell e da Intel.
- Bufferbloat em 27 s, com 55 MB usados, e o download do instalador do WebView2 com a assinatura da Microsoft conferida.
- `cargo test`: 380 de 384 passaram com o PC ocupado. As quatro falhas eram dos próprios testes, corrigidos depois.

**Validado no Alienware (modo completo, segunda vez, já corrigido)**
- Limite da GPU em 1470 MHz: em carga total o consumo caiu de 73,5 para 42,8 W e voltou a 75,2 W ao devolver.
- Latência por driver: 22 intervalos seguidos, nenhum sem DPC. FPS: 135 medidos contra 135,9 entregues; 1% low igual (36).

**Corrigido depois disso**
- Todo acesso à internet falhava no Windows de verdade: a sessão era fechada antes de ler a resposta, e o Windows cancela a leitura. No Wine funcionava. Afetava a Central de Drivers, o bufferbloat, o HowManyFPS e o instalador do WebView2.
- A RTX 3060 do notebook informa uma faixa em watts, mas recusa a mudança. O app agora percebe e limita o clock, também no Modo Eco e nos perfis.
- O gráfico de latência alternava com zeros, porque o Windows entrega os eventos em lotes. Agora cada evento entra na hora em que aconteceu.
- Uma medição antiga do tempo de inicialização parecia ser da última; o consumo da RAM aparecia como 0 W em processadores que não o medem.
- Pela linha de comando, entrada e saída redirecionadas se perdiam.
- O nome do programa sumia na tela de Inicialização com a janela estreita.
- A nota do bufferbloat saía de poucas respostas quando a conexão piorava, porque cada ping esperava o anterior. Agora o ritmo
  é fixo, os pacotes perdidos entram na conta e a tela avisa se a conexão já falhava em repouso.
- A linha de comando recusava a entrada do PowerShell, que põe uma marca invisível (BOM) no começo.
- O título do instalador saía borrado e a última tela da remoção ainda dizia "Apagando os arquivos...".
- Em uma conta comum, o modo completo abre com a conta do administrador que digitou a senha, e os ajustes pessoais iam para
  ela sem aviso. A interface agora mostra de quem é a conta.
- Uma DLL largada ao lado do app portátil podia entrar nele. As do sistema agora só vêm da pasta do Windows.
- Com o PC muito ocupado, o OpenRGB demorava a responder e era tratado como uma versão antiga, o que derrubava a conexão. Agora
  a versão vem da ordem das respostas, não de um prazo.

- Interromper `cargo test` no meio deixava ajustes da pessoa trocados no Windows (gravação da Game Bar e lista de
  inicialização). Agora os testes gravam em uma área própria do Registro, só na memória, que o Windows não lê.

**Versão final (4093a98) no Alienware, sem elevar**
- Abre com dados nas telas, 64 de 66 sensores com valor, NVML ativa e `--quit` em 1,1 s. A trava de DLLs não atrapalhou nada.
- `cargo test` interrompido com a volta da pessoa: 353 de 394 passaram, nenhuma falha até ali, inclusive as duas de antes.
- Instalador com janelas, no pacote anterior: Windows igual ao de antes e 7,4 s do clique até a janela do app.
- **Falta repetir nesta versão**: instalador com janelas, benchmark, stress e jogos (`onda3`, `onda4`, `onda5b`), com o PC livre
  por uns 30 minutos.

**Ainda sem validação em hardware**
- O driver PawnIO (temperatura por núcleo e tempos da RAM).
- Placas AMD (ADLX), iCUE e Chroma com hardware, display externo em porta serial e a instalação do WebView2 em um Windows 10 sem ele.
- Sem assinatura digital: o SmartScreen avisa na primeira abertura.

**Corrigido**: a versão final procurava `sensors\` e `icue\` também na pasta do código-fonte de quem compilou; outro programa poderia colocar ali um executável que rodaria como Admin.
Também: título da auditoria cortado no cartão estreito, um serviço do Xbox listado como programa em segundo plano e a tela de RGB sem avisar quem já controla as luzes.
