# alkaline

Suíte de diagnóstico, desempenho, controle e otimização para Windows 10 e 11. As leituras vêm do hardware, sem valores
inventados, e toda mudança no Windows pode ser desfeita.

## Usar

`scripts/build-release.ps1` gera dois arquivos na pasta `release`:

- **Instalador**: um clique, sem Administrador. Para remover, use Configurações > Aplicativos.
- **Portátil**: extraia a pasta e abra `alkaline.exe`.

Na primeira vez o Windows pode mostrar "O Windows protegeu o computador", porque o programa ainda não tem assinatura
digital. Clique em "Mais informações" e em "Executar assim mesmo".

O app funciona sem Administrador. Medidor de FPS, latência por driver, limite da placa de vídeo e ventoinhas precisam do
modo completo, que abre com um clique dentro dele. Nada sai para a internet sem um clique seu.

## Desenvolver

São necessários o Node 20 ou mais novo, o Rust e, no Windows, as Build Tools do Visual Studio (C++). Com o SDK do .NET 8,
o componente de sensores profundos também entra no pacote.

```powershell
npm ci
npx tauri dev
powershell -ExecutionPolicy Bypass -File scripts\build-release.ps1 -Check   # verificações, portátil e instalador
```

- [CLAUDE.md](CLAUDE.md): arquitetura, convenções e armadilhas do Windows já mapeadas
- [ROADMAP.md](ROADMAP.md): as 32 funcionalidades, por onda
- [PROGRESS.md](PROGRESS.md): o que foi feito, validado e corrigido

Licença [MIT](LICENSE). As licenças dos componentes de terceiros vão no pacote, em `LICENCAS.txt`.
