# ROADMAP — alkaline

Legenda: `[ ]` pendente · `[x]` concluído (backend real + interface + verificações).
O número entre parênteses é o do catálogo de 32 funcionalidades.

## Onda 1 — Fundação, identidade e telemetria base
- [ ] Projeto Tauri v2, contrato IPC tipado, modo `--cli`
- [ ] Design system claro/escuro, barra de título própria, sidebar dos 6 pilares, rodapé de telemetria
- [ ] Paleta de comandos (Ctrl + K), bandeja com janela destruída, instância única
- [ ] Elevação em 1 clique preservando a aba
- [ ] Provedores: Windows (PDH/NT), NVML/NVAPI, ADL, D3DKMT, WMI de fabricante, sidecar
- [ ] (1) Visão geral + auditoria de saúde
- [ ] (4) Sistema completo + inspetor PCIe/USB
- [ ] (5) Sensores em tempo real
- [ ] (6) Placa de vídeo
- [ ] (8) Saúde de discos
- [ ] (9) Energia e custo
- [ ] (13) Exportação HTML/JSON/PNG e modo anonimizado

## Onda 2 — Diagnóstico profundo, Caixa-Preta, rede e periféricos
- [ ] (3) Caixa-Preta de 15 min com detecção de queda
- [ ] (7) Raio-X de throttling
- [ ] (10) Tradutor de tela azul e crashes
- [ ] (11) Latência DPC
- [ ] (12) Quem está usando meu hardware
- [ ] (24) Rede: origem do lag, bufferbloat, banda por processo, ping, LAN
- [ ] (25) Periféricos: monitor, mouse, teclado, controle, áudio

## Onda 3 — Stress, benchmarks e snapshots
- [ ] (19) Stress CPU/GPU com corte térmico
- [ ] (20) Teste de RAM + vigia WHEA
- [ ] (21) Seis benchmarks com histórico
- [ ] (22) Snapshots e comparador

## Onda 4 — Jogos, overlay e automação
- [ ] (14) FPS estimado
- [ ] (15) Detector de gargalo
- [ ] (16) Overlay
- [ ] (17) Perfis automáticos
- [ ] (18) Jogos e saves

## Onda 5 — Manutenção reversível e controle térmico
- [ ] Motor de rollback + ponto de restauração
- [ ] (26) Otimizador do Windows
- [ ] (2) Assistente pós-formatação
- [ ] (27) Mapa de disco + limpador de shaders
- [ ] (28) USB/COM fantasmas
- [ ] (29) Inicialização e tarefas
- [ ] (23) Power limit, curvas de ventoinha, modo eco, estabilidade, guia de BIOS

## Onda 6 — Ecossistema, auditoria e empacotamento
- [ ] (30) Central de drivers
- [ ] (31) RGB
- [ ] (32) Painel remoto, saída serial, mini-widget
- [ ] Auditoria de desempenho, memória e bugs
- [ ] `scripts/build-release.ps1`: portátil + instalador NSIS
