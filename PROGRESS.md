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

