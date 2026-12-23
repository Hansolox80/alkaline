<#
.SYNOPSIS
  Gera o alkaline portátil (.zip) e o instalador de um clique (.exe) na pasta release.

.DESCRIPTION
  Precisa do Node 20 ou mais novo e do Rust. No Windows, também das Build Tools do Visual Studio (C++).
  Com o SDK do .NET instalado, compila e inclui o componente de sensores profundos. Sem ele, o app fica só com os
  provedores nativos. Também roda no Linux, com PowerShell 7, NSIS, libayatana-appindicator3-dev (exigida pelo Tauri) e as
  bibliotecas da Microsoft para o lld-link.

.PARAMETER Check
  Antes de gerar, roda formatação, clippy, tipos e todos os testes.

.PARAMETER NoSensors
  Não inclui o componente de sensores, mesmo com o SDK do .NET instalado.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\build-release.ps1 -Check
#>
[CmdletBinding()]
param([switch]$Check, [switch]$NoSensors)

$ErrorActionPreference = 'Stop'
$clock = [Diagnostics.Stopwatch]::StartNew()
$windows = $env:OS -eq 'Windows_NT'
$target = 'x86_64-pc-windows-msvc'
$root = Split-Path $PSScriptRoot
$release = Join-Path $root 'release'
$stage = Join-Path $release 'montagem'
$app = Join-Path $stage 'alkaline'
$utf8 = New-Object Text.UTF8Encoding $false
# No Windows, `npm` sozinho chama um script .ps1, que a política de execução pode barrar.
$npm = if ($windows) { 'npm.cmd' } else { 'npm' }
$npx = if ($windows) { 'npx.cmd' } else { 'npx' }
# O SDK do .NET envia estatísticas de uso para a Microsoft se ninguém desligar.
$env:DOTNET_CLI_TELEMETRY_OPTOUT = '1'

function Step([string]$Name, [scriptblock]$Command) {
    Write-Host ''
    Write-Host "== $Name" -ForegroundColor White
    & $Command
    if ($LASTEXITCODE) { throw "Falhou: $Name (código $LASTEXITCODE)." }
}

function Need([string]$Command, [string]$Hint) {
    if (-not (Get-Command $Command -ErrorAction SilentlyContinue)) { throw "Não encontrei o $Command. $Hint" }
}

Need 'node' 'Instale o Node 20 ou mais novo: https://nodejs.org'
Need 'cargo' 'Instale o Rust: https://rustup.rs'
if (-not $windows) { Need 'makensis' 'Instale o pacote nsis.' }

Push-Location $root
try {
    $version = (Get-Content package.json -Raw -Encoding UTF8 | ConvertFrom-Json).version

    $installed = 'node_modules/.package-lock.json'
    if (-not (Test-Path $installed) -or (Get-Item package-lock.json).LastWriteTime -gt (Get-Item $installed -Force).LastWriteTime) {
        Step 'Dependências da interface' { & $npm ci --no-audit --no-fund }
    }
    if ((Get-Command rustup -ErrorAction SilentlyContinue) -and -not ((& rustup target list --installed) -contains $target)) {
        Step 'Alvo do Rust' { & rustup target add $target }
    }

    if ($Check) {
        Step 'Tipos' { & $npx tsc --noEmit }
        Step 'Testes da interface' { & $npx vitest run }
        Push-Location src-tauri
        try {
            Step 'Formatação' { & cargo fmt --check }
            Step 'Clippy' { & cargo clippy --target $target --all-targets --locked -- -D warnings }
            Step 'Testes' { & cargo test --target $target --locked }
        } finally { Pop-Location }
    }

    if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
    New-Item $app -ItemType Directory -Force | Out-Null

    # Sensores profundos: opcionais, só com o SDK do .NET.
    $sdk = if (-not $NoSensors -and (Get-Command dotnet -ErrorAction SilentlyContinue)) { & dotnet --list-sdks } else { $null }
    if ($sdk) {
        Step 'Componente de sensores' {
            & dotnet build sidecar/alkaline-sensors -c Release -o (Join-Path $app 'sensors') --nologo -v quiet
        }
        Get-ChildItem (Join-Path $app 'sensors') -Include *.pdb, *.xml -Recurse | Remove-Item
    } else {
        Write-Host ''
        Write-Host '== Componente de sensores: fora desta versão (sem SDK do .NET ou com -NoSensors)' -ForegroundColor Yellow
    }

    New-Item (Join-Path $app 'icue') -ItemType Directory | Out-Null
    Copy-Item src-tauri/resources/icue/iCUESDK.x64_2019.dll, src-tauri/resources/icue/LICENSE.txt (Join-Path $app 'icue')
    Step 'Licenças' {
        # Sem o tipo, uma lista de um item vira texto e não chega ao Node.
        [string[]]$extra = if ($sdk) { '--sensors' } else { @() }
        & node scripts/licenses.mjs (Join-Path $app 'LICENCAS.txt') @extra
    }

    # Tudo que já está na montagem vai também para o instalador, no mesmo lugar.
    $resources = [ordered]@{}
    foreach ($f in Get-ChildItem $app -Recurse -File | Sort-Object FullName) {
        $to = $f.FullName.Substring($app.Length + 1).Replace('\', '/')
        $resources["../release/montagem/alkaline/$to"] = $to
    }
    $config = Join-Path $stage 'tauri.release.json'
    [IO.File]::WriteAllText($config, (@{ bundle = @{ resources = $resources } } | ConvertTo-Json -Depth 5), $utf8)

    Step 'App e instalador' { & $npx tauri build --ci --target $target --bundles nsis --config $config -- --locked }

    $out = Join-Path $root "src-tauri/target/$target/release"
    Copy-Item (Join-Path $out 'alkaline.exe') $app
    Copy-Item scripts/LEIA-ME.txt $app

    $setup = Join-Path $release "alkaline-$version-instalador.exe"
    $zip = Join-Path $release "alkaline-$version-portatil.zip"
    Copy-Item (Join-Path $out "bundle/nsis/alkaline_${version}_x64-setup.exe") $setup -Force

    # O Compress-Archive do Windows PowerShell 5 grava barras invertidas, que outros programas não entendem.
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    if (Test-Path $zip) { Remove-Item $zip }
    $archive = [IO.Compression.ZipFile]::Open($zip, 'Create')
    try {
        foreach ($f in Get-ChildItem $app -Recurse -File | Sort-Object FullName) {
            $name = 'alkaline/' + $f.FullName.Substring($app.Length + 1).Replace('\', '/')
            [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $f.FullName, $name, 'Optimal') | Out-Null
        }
    } finally { $archive.Dispose() }

    $sums = Get-Item $setup, $zip | ForEach-Object { '{0}  {1}' -f (Get-FileHash $_ -Algorithm SHA256).Hash.ToLower(), $_.Name }
    [IO.File]::WriteAllText((Join-Path $release 'SHA256.txt'), (($sums -join "`r`n") + "`r`n"), $utf8)

    Write-Host ''
    Write-Host ("Pronto em {0:n0} s, na pasta release:" -f $clock.Elapsed.TotalSeconds) -ForegroundColor Green
    Get-Item $setup, $zip | ForEach-Object { Write-Host ('  {0}  ({1:n1} MB)' -f $_.Name, ($_.Length / 1MB)) }
} finally {
    Pop-Location
}
