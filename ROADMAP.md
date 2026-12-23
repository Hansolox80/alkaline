# ROADMAP — alkaline

Legenda: `[ ]` pendente · `[x]` concluído (backend real + interface + verificações).
O número entre parênteses é o do catálogo de 32 funcionalidades.

## Onda 1 — Fundação, identidade e telemetria base
- [x] Projeto Tauri v2, contrato IPC tipado, modo `--cli`
- [x] Design system claro/escuro, barra de título própria, sidebar dos 6 pilares, rodapé de telemetria
- [x] Paleta de comandos (Ctrl + K), bandeja com janela destruída, instância única
- [x] Elevação em 1 clique preservando a aba
- [x] Provedores: Windows (PDH/NT), NVML/NVAPI, ADL, D3DKMT, WMI de fabricante, sidecar
- [x] (1) Visão geral + auditoria de saúde
- [x] (4) Sistema completo + inspetor PCIe/USB
- [x] (5) Sensores em tempo real
- [x] (6) Placa de vídeo
- [x] (8) Saúde de discos
- [x] (9) Energia e custo
- [x] (13) Exportação HTML/JSON/PNG e modo anonimizado

## Onda 2 — Diagnóstico profundo, Caixa-Preta, rede e periféricos
- [x] (3) Caixa-Preta de 15 min com detecção de queda
- [x] (7) Raio-X de throttling
- [x] (10) Tradutor de tela azul e crashes
- [x] (11) Latência DPC
- [x] (12) Quem está usando meu hardware
- [x] (24) Rede: origem do lag, bufferbloat, banda por processo, ping, LAN
- [x] (25) Periféricos: monitor, mouse, teclado, controle, áudio

## Onda 3 — Stress, benchmarks e snapshots
- [x] (19) Stress CPU/GPU com corte térmico
- [x] (20) Teste de RAM + vigia WHEA
- [x] (21) Seis benchmarks com histórico
- [x] (22) Snapshots e comparador

## Onda 4 — Jogos, overlay e automação
- [x] (14) FPS estimado
- [x] (15) Detector de gargalo
- [x] (16) Overlay
- [x] (17) Perfis automáticos
- [x] (18) Jogos e saves

## Onda 5 — Manutenção reversível e controle térmico
- [x] Motor de rollback + ponto de restauração
- [x] (26) Otimizador do Windows
- [x] (2) Assistente pós-formatação
- [x] (27) Mapa de disco + limpador de shaders
- [x] (28) USB/COM fantasmas
- [x] (29) Inicialização e tarefas
- [x] (23) Power limit, curvas de ventoinha, modo eco, estabilidade, guia de BIOS

## Onda 6 — Ecossistema, auditoria e empacotamento
- [x] (30) Central de drivers
- [x] (31) RGB por OpenRGB, iCUE e Chroma
- [x] (32) Painel remoto, saída serial, mini-widget
- [x] Auditoria de desempenho, memória e bugs
- [ ] `scripts/build-release.ps1`: portátil + instalador NSIS
