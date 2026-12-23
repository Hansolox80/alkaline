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

**Limites do ambiente**: a cena 3D foi conferida por software no contêiner e precisa da GPU real para medir FPS.

