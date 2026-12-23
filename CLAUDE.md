# alkaline — guia de arquitetura e convenções

Suíte de diagnóstico, desempenho, controle e otimização para Windows 10/11.
O nome é sempre `alkaline`, em minúsculo, inclusive em títulos de janela, instalador e textos.

## Princípios que não se negociam

1. **Dados honestos.** Nenhum valor inventado, simulado ou "aproximado em silêncio". Toda leitura usa `SensorValue`
   (`Available | RequiresAdmin | Unsupported | Unavailable(motivo)`) e a UI mostra o estado. Estimativas são rotuladas como estimativa.
2. **Tudo que altera o Windows passa por `core::rollback`.** O registro é gravado em disco *antes* da alteração.
3. **Offline por padrão.** Só acessa a internet por ação explícita do usuário (bufferbloat, drivers, HowManyFPS).
4. **Sem Admin o app abre e funciona.** Recursos elevados mostram o banner "Desbloquear modo completo".
5. **PT-BR correto**, frases curtas, siglas explicadas em tooltip (`src/lib/glossary.ts`).

## Estrutura

```
src-tauri/src/
  main.rs            entrada: --cli, --devbridge (debug), --quit, --webview2 e --uninstall (instalador) ou app
  uninstall.rs       o que é desfeito no Windows antes de remover o app
  webview2.rs        instala o WebView2 oficial quando falta (alguns Windows 10)
  app.rs             janela, bandeja, ciclo de vida do Tauri
  routes.rs          tabela única de comandos IPC ("modulo.acao" -> handler tipado)
  core/              infraestrutura: value, error, ctx, config, paths, rollback, elevation, telemetry,
                     wmi (thread COM própria), etw, reg, http, providers/* (fontes de sensores),
                     errlog (falhas internas em `erros.log`),
                     worker (trabalhos longos), heavy (um teste pesado por vez), load (carga de CPU),
                     hwwatch (erros WHEA), frames (imagem ao vivo), frametimes (1% low), sys/* (Windows),
                     fps (medidor por ETW), hud (painéis nativos: overlay e mini-widget), scan (varredura paralela de pastas),
                     wipe (limpeza que preserva arquivos em uso), store (nomes de apps da Loja), autostart,
                     gpuctl (limite de watts ou clock da GPU), tweaks (ajustes do Windows reversíveis), folders, fmt,
                     audio (volume da saída), ip (conexões e portas), httpd (HTTP e WebSocket locais), serial (portas COM)
  modules/<modulo>/  um diretório por funcionalidade; não importam uns aos outros, só `core`
                     (exceção documentada: módulos agregadores `overview`, `export`, `snapshots`, `profiles`, `assistant`)
src/
  components/ui/     design system (Card, Button, Toggle, Tabs, SensorText, LineChart...)
  layout/            TitleBar, Sidebar, CommandPalette, AdminBanner
  modules/<modulo>/  telas; espelham os módulos do backend
  lib/               ipc (transporte), telemetry (store), format, measure, compare, glossary
  lab/               janelas próprias: testes de monitor e cenas 3D (WebGL2) do stress e do benchmark
  types/ipc.ts       contrato espelhado do Rust; `cargo test contract` confere se os comandos batem
src-tauri/installer/alkaline.nsi   modelo do instalador de um clique (NSIS), preenchido pelo Tauri
sidecar/alkaline-sensors/   sensores profundos (C# net472 + LibreHardwareMonitorLib), JSON por stdin/stdout
scripts/build-release.ps1   gera portátil e instalador em `release/` (`-Check` roda antes todas as verificações)
scripts/licenses.mjs        junta as licenças de tudo que é distribuído
scripts/hw/                 roteiros de validação no PC real, usados por `drive.mjs`
src-tauri/examples/quadros.rs   programa de teste com FPS conhecido, para conferir o medidor
```

## IPC

- Existe **um** comando Tauri, `api(cmd, args)`. Ele roda `routes::dispatch` em `spawn_blocking`; nenhum handler ocupa a thread principal.
- Para adicionar um comando: escreva o handler `fn(&Ctx, Args) -> Res<T>` no módulo, registre em `routes.rs` e declare em `src/types/ipc.ts`.
- Trabalhos longos seguem o padrão `start` / `status` / `stop`; a UI consulta `status` enquanto a tela está visível (`usePoll`).
- Estado de execução de cada módulo fica em um `static` do próprio módulo. Estado compartilhado fica em `Ctx`.
- O segundo comando, `frame(source)`, devolve uma imagem em bytes (largura, altura, RGBA): `bench` (benchmarks) ou `overlay` (prévia).
- Comando novo de leitura entra também em `scripts/contract-steps.json`, usado para conferir o contrato no hardware real.
- O mesmo `dispatch` atende `alkaline.exe --cli <cmd> [json]`, usado em testes no hardware real.
  `--cli -` conversa por entrada e saída padrão, um JSON por linha: é como `scripts/hw/admin.mjs` testa o modo completo sem abrir porta.

## Design tokens (`src/index.css`)

| Token | Escuro | Claro |
|---|---|---|
| canvas | `#1A1D20` | `#F4F5F7` |
| chrome (titlebar/sidebar) | `#1F2327` | `#ECEEF1` |
| card | `#24282D` → `#21252A` | `#FFFFFF` |
| borda | `rgba(255,255,255,.08)` | `#E2E5E9` |
| pílula ativa | `#30353B` | `#DDE1E6` |
| texto / secundário | `#F3F5F7` / `#949CA5` | `#181B1F` / `#5B636D` |
| trilha / preenchimento | `#16191C` / `#8E97A2` | `#E6E9ED` / `#6B7480` |
| saudável / atenção / crítico | `#6EE7B7` `#5CA984` / `#E5B567` / `#E06C75` | tons mais escuros dos mesmos matizes |

- Cor só com significado. Sem neon, sem gradientes chamativos, sem sombras coloridas.
- `tabular-nums` em todo número dinâmico (classe `num`).
- Cartões: `rounded-xl`, borda de 1px, `p-5`/`p-6`.
- Nada de animação contínua com a janela parada: cada quadro redesenhado custa CPU.
- Gráficos: Canvas 2D próprio (`LineChart`). Nada de bibliotecas de gráficos.

## Convenções

- Rust: `cargo fmt`, `clippy` sem avisos. `unsafe` só em torno de FFI, com handles em tipos RAII (`core::win::Handle`, `RegKey`...).
- Erros de API: `ApiError { code, message }`; `code = "requires_admin"` faz a UI mostrar o banner de elevação.
- TypeScript strict; nada de `any`. Timers e listeners sempre com limpeza no `useEffect`.
- Unidades: temperatura °C, potência W, clock MHz, memória em bytes no IPC (formatação só na UI).

## Armadilhas do Windows já mapeadas

- **DLLs de GPU** (`nvml.dll`, `nvapi64.dll`, `atiadlxx.dll`, `amdadlx64.dll`): só em runtime, por `core::win::system_dll`. Nunca `#[link]`.
  Ela e o `/DEPENDENTLOADFLAG` de `.cargo/config.toml` limitam a busca ao System32: uma DLL largada ao lado do exe não entra.
- **Optimus**: consultar NVML acorda a GPU dedicada em notebooks. Antes, `core::providers::gpu` verifica o estado de energia do dispositivo.
- **PDH** tem nomes traduzidos: use sempre `PdhAddEnglishCounterW`.
- **WMI/COM**: só pela thread de `core::wmi`, com timeout. Nunca `CoInitialize` em thread do Tokio.
- **WebView2 é processo separado**: para gastar pouco na bandeja a janela é *destruída*, não escondida.
- **Janela principal sem GPU** (`--disable-gpu --enable-low-end-device-mode`): economiza cerca de 60 MB. Só a janela
  `scene` (3D) liga a GPU, com pasta de dados própria, porque argumentos diferentes não dividem a mesma pasta.
- **IDs de evento ETW** exigem Admin (sessão em tempo real). Encerrar a sessão ao sair e limpar sessões órfãs pelo nome ao iniciar.
- **Console**: processos filhos (`powercfg`, `schtasks`) com `CREATE_NO_WINDOW`; a saída vem na página de código OEM.
- **SMBIOS** usa 0 e 0xFFFF para "desconhecido"; tamanho 0x7FFF indica campo estendido.
- **Sidecar**: vive dentro de um Job Object com `KILL_ON_JOB_CLOSE`; ao perder o stdin ele devolve as ventoinhas ao automático.
- **PawnIO**: sem esse driver assinado, nenhum programa de usuário lê MSR (temperatura por núcleo Intel/AMD). O app informa isso.
- **FPS**: só com Admin (sessão ETW `alkaline-fps`). `core::fps::watch` renova o prazo; sem consultas por 4 s a sessão fecha.
- **Alto Desempenho oculto**: `power::ensure_scheme` cria uma cópia com GUID fixo do alkaline; o rollback a apaga.
- **Runtime C estático** (`+crt-static`): o usuário não precisa do VC++ Redistributable.
- **Ventoinhas**: quem escreve rotação é `fans::engine`. Um processo irmão (`--fan-guard <pasta>`) devolve o automático se
  o app cair. Na Alienware o WMI só aceita um reforço somado à curva do firmware (`control: 'boost'`).
- **Hard links**: `core::scan` conta cada arquivo uma vez pelo índice da MFT; sem isso jogos da Steam somavam em dobro.
- **Tarefas agendadas**: `GetTasks` só devolve as ocultas com `TASK_ENUM_HIDDEN`. Mudar uma tarefa guarda o XML inteiro.
- **Nomes da Loja** vêm como `ms-resource:`; `core::store` resolve pelo pacote. Nunca mostrar o nome interno.
- **Memória do WebView2**: `App.tsx` pede uma coleta 2,5 s depois de trocar de tela; fora de foco por 30 s a janela passa
  ao nível baixo de memória. Só a lista de argumentos em `app.rs` vale: `--disable-features` repetido, o último ganha.
- **Data de driver** é meia-noite em UTC: formate com `driverDate` (UI) ou `utc_date` (Rust), senão cai no dia anterior.
- **IDs de dispositivo** (`DEVPKEY_Device_Parent` e afins) vêm com maiúsculas diferentes; compare sem diferenciar.
- **Páginas de driver**: Intel e MSI respondem 403 a programas. Nesses casos só há link e aviso, nunca versão suposta.
- **RGB**: uma thread só (`rgb::engine`) fala com OpenRGB, iCUE e Chroma. `rgb_original.json` guarda as cores de antes e some
  ao devolver. Componentes `slow` gravam na própria memória: nada de animação neles. A biblioteca `icue\` (MIT) vai ao lado do exe.
- **Painel remoto**: só leitura, por princípio; nenhuma rota pode alterar o PC. O código vai no QR Code depois do `#`, e só
  aparelhos da mesma sub-rede entram. A página é `modules/remote/page.html`, sem nada de fora.
- **Firewall do Windows**: bloquear vence permitir. Quem cancela a pergunta do Windows fica com regras de bloqueio ligadas.
- **Janela sem foco** (`WS_EX_NOACTIVATE`) não acompanha o mouse na movimentação padrão; `core::hud` arrasta por conta própria.
- **Conectar em porta fechada de localhost** demora mais de 1 s no Windows; confira antes com `core::ip::is_listening`.
- **Leitura parada parece leitura boa**: quem corta um teste por temperatura compara o `ts` da telemetria. O mesmo `ts` duas vezes
  é sensor perdido, não temperatura estável.
- **Antivírus e backup seguram arquivos** por instantes: leia e grave dados só por `core::paths` (`read_json`, `write_atomic`),
  que tentam de novo e gravam um de cada vez. Histórico de restauração que não abre bloqueia qualquer mudança no Windows.
- **Conta comum**: o Windows pede a senha de um administrador e o app elevado roda com a conta dele, com outro `HKCU` e outra
  pasta de dados. `elevation::other_account` percebe e a interface avisa.
- **Acesso negado** só vira `requires_admin` se o app ainda não estiver elevado (`error::denied_code`).
- **O Wine perdoa o que o Windows não perdoa**: rode `cargo test` também em um Windows de verdade. Exemplo: o WinHTTP cancela
  a leitura quando a sessão ou a conexão fecha, por isso `core::http::Response` segura as duas até o fim.
- **`AttachConsole`** troca a entrada e a saída redirecionadas pelas do console; `cli.rs` devolve as originais. O PowerShell
  pode pôr um BOM no começo da entrada e não espera programas de janela: termine o comando com `| Out-Host`.
- **Um ping de cada vez** rareia justo quando a conexão piora: `network::bloat` envia em ritmo fixo, e pacote perdido vale
  como o mais lento.
- **Testes no PC da pessoa**: espere a condição com `core::until`, nunca um tempo fixo, e compare o Windows com o que havia
  antes, não com um valor suposto. Um teste não fecha programas dela nem mexe no cursor (`core::hud` tem um próprio para testes).
  Nos testes, `Hive::Hkcu` é uma chave só do processo, na memória (`core::reg`): interromper no meio não troca ajuste nenhum.
- **Prazo vencido não prova nada**: um PC ocupado responde tarde. A versão do OpenRGB, por exemplo, sai da ordem das respostas:
  pede a versão e a contagem, e só um servidor antigo responde direto a segunda.
- **ETW em tempo real entrega em lotes**, cerca de uma vez por segundo: use a hora do evento (`Event::qpc`), não a da chegada.
- **Limite em watts nos notebooks**: a NVML informa a faixa, mas desde o driver 530 a NVIDIA recusa a mudança. `core::gpuctl`
  passa para o limite de clock, e todo limite guardado leva a sua unidade.

- **Arquivos ao lado do exe** (`sensors\`, `icue\`): só por `core::paths::beside_exe`. Procurar também na pasta do código ou na
  pasta atual, em release, deixaria qualquer programa trocar um executável que roda como Admin.
- **Fechar o app de fora**: só `alkaline.exe --quit`, que devolve ventoinhas, luzes e limites. `taskkill` deixa isso para a
  próxima abertura.
- **Instalador**: o modelo padrão do Tauri remove a versão antiga antes de instalar a nova, o que desfaria os ajustes da pessoa
  a cada atualização. O nosso só troca os arquivos. Sem assinatura digital, o SmartScreen avisa na primeira vez.

## Verificações

```
cd src-tauri && cargo fmt --check && cargo clippy --all-targets && cargo test
npx tsc --noEmit && npm run build && npm test
```
No contêiner Linux de build acrescente `--target x86_64-pc-windows-msvc` (testes rodam no Wine).

Vazamentos: `cargo test --lib -- --ignored --nocapture leituras_nao_vazam` repete todas as leituras e conta handles, threads e
objetos gráficos; `ligar_e_desligar` faz o mesmo ligando e desligando cada recurso (abre uma porta de rede). Rode um por vez.
