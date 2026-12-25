<#
.SYNOPSIS
  Builds the portable alkaline (.zip) and the one-click installer (.exe) into the release folder.

.DESCRIPTION
  Needs Node 20 or newer and Rust. On Windows, also the Visual Studio Build Tools (C++).
  With the .NET SDK installed, it also builds and includes the deep sensors component. Without it, the app keeps only its
  native providers. It runs on Linux too, with PowerShell 7, NSIS, libayatana-appindicator3-dev (required by Tauri) and
  the Microsoft libraries for lld-link.

  Everything it writes to the release folder:
    alkaline-<version>-setup.exe             one-click installer
    alkaline-<version>-portable-win64.zip    portable version
    SHA256SUMS.txt                           checksums of both, already verified

.PARAMETER Check
  Runs formatting, clippy, type checking and every test before building.

.PARAMETER NoSensors
  Leaves out the sensors component, even with the .NET SDK installed.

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
$stage = Join-Path $release 'stage'
$app = Join-Path $stage 'alkaline'
$sums = Join-Path $release 'SHA256SUMS.txt'
$utf8 = New-Object Text.UTF8Encoding $false
# On Windows, `npm` alone calls a .ps1 script, which the execution policy may block.
$npm = if ($windows) { 'npm.cmd' } else { 'npm' }
$npx = if ($windows) { 'npx.cmd' } else { 'npx' }
# The .NET SDK sends usage statistics to Microsoft unless somebody turns them off.
$env:DOTNET_CLI_TELEMETRY_OPTOUT = '1'

function Step([string]$Name, [scriptblock]$Command) {
    Write-Host ''
    Write-Host "== $Name" -ForegroundColor White
    & $Command
    if ($LASTEXITCODE) { throw "Failed: $Name (exit code $LASTEXITCODE)." }
}

function Need([string]$Command, [string]$Hint) {
    if (-not (Get-Command $Command -ErrorAction SilentlyContinue)) { throw "$Command was not found. $Hint" }
}

function Get-Sha256([string]$Path) { (Get-FileHash $Path -Algorithm SHA256).Hash.ToLower() }

# The version of the release. The three manifests have to agree, or nothing is built.
function Get-ReleaseVersion {
    $json = { param($file) (Get-Content $file -Raw -Encoding UTF8 | ConvertFrom-Json).version }
    # The first `version` of Cargo.toml is the one of the package itself.
    $cargo = [regex]::Match((Get-Content src-tauri/Cargo.toml -Raw -Encoding UTF8), '(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
    $found = [ordered]@{
        'src-tauri/Cargo.toml'      = $cargo
        'src-tauri/tauri.conf.json' = & $json 'src-tauri/tauri.conf.json'
        'package.json'              = & $json 'package.json'
    }
    if (@($found.Values | Select-Object -Unique).Count -ne 1) {
        $list = ($found.GetEnumerator() | ForEach-Object { "  $($_.Key): $($_.Value)" }) -join "`n"
        throw "The versions are out of sync:`n$list"
    }
    if ($cargo -notmatch '^\d+\.\d+\.\d+(-(beta|rc)\.[1-9]\d*)?$') {
        throw "'$cargo' does not follow VERSIONING.md: use X.Y.Z, X.Y.Z-beta.N or X.Y.Z-rc.N."
    }
    $cargo
}

Need 'node' 'Install Node 20 or newer: https://nodejs.org'
Need 'cargo' 'Install Rust: https://rustup.rs'
if (-not $windows) { Need 'makensis' 'Install the nsis package.' }

Push-Location $root
try {
    $version = Get-ReleaseVersion
    Write-Host "alkaline $version" -ForegroundColor White

    $installed = 'node_modules/.package-lock.json'
    if (-not (Test-Path $installed) -or (Get-Item package-lock.json).LastWriteTime -gt (Get-Item $installed -Force).LastWriteTime) {
        Step 'Interface dependencies' { & $npm ci --no-audit --no-fund }
    }
    if ((Get-Command rustup -ErrorAction SilentlyContinue) -and -not ((& rustup target list --installed) -contains $target)) {
        Step 'Rust target' { & rustup target add $target }
    }

    # Deep sensors: optional, only with the .NET SDK.
    $sdk = if (-not $NoSensors -and (Get-Command dotnet -ErrorAction SilentlyContinue)) { & dotnet --list-sdks } else { $null }

    if ($Check) {
        Step 'Types' { & $npx tsc --noEmit }
        Step 'Interface tests' { & $npx vitest run }
        Push-Location src-tauri
        try {
            Step 'Formatting' { & cargo fmt --check }
            Step 'Clippy' { & cargo clippy --target $target --all-targets --locked -- -D warnings }
            Step 'Tests' { & cargo test --target $target --locked }
        } finally { Pop-Location }
        if ($sdk) { Step 'Sensors component tests' { & node scripts/test-sensors.mjs } }
    }

    if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
    New-Item $app -ItemType Directory -Force | Out-Null

    if ($sdk) {
        Step 'Sensors component' {
            & dotnet build sidecar/alkaline-sensors -c Release -o (Join-Path $app 'sensors') --nologo -v quiet
        }
        Get-ChildItem (Join-Path $app 'sensors') -Include *.pdb, *.xml -Recurse | Remove-Item
    } else {
        Write-Host ''
        Write-Host '== Sensors component: not in this build (no .NET SDK, or -NoSensors)' -ForegroundColor Yellow
    }

    New-Item (Join-Path $app 'icue') -ItemType Directory | Out-Null
    Copy-Item src-tauri/resources/icue/iCUESDK.x64_2019.dll, src-tauri/resources/icue/LICENSE.txt (Join-Path $app 'icue')
    Step 'Licenses' {
        # Without the type, a list with one item becomes a string and doesn't reach Node.
        [string[]]$extra = if ($sdk) { '--sensors' } else { @() }
        & node scripts/licenses.mjs (Join-Path $app 'LICENSES.txt') @extra
    }

    # Everything already in the stage folder also goes into the installer, in the same place.
    $resources = [ordered]@{}
    foreach ($f in Get-ChildItem $app -Recurse -File | Sort-Object FullName) {
        $to = $f.FullName.Substring($app.Length + 1).Replace('\', '/')
        $resources["../release/stage/alkaline/$to"] = $to
    }
    $config = Join-Path $stage 'tauri.release.json'
    [IO.File]::WriteAllText($config, (@{ bundle = @{ resources = $resources } } | ConvertTo-Json -Depth 5), $utf8)

    Step 'App and installer' { & $npx tauri build --ci --target $target --bundles nsis --config $config -- --locked }

    $out = Join-Path $root "src-tauri/target/$target/release"
    Copy-Item (Join-Path $out 'alkaline.exe') $app
    # The mark that keeps the data next to the executable. Only in the .zip: the installed copy uses the account folders.
    Copy-Item scripts/README.txt, scripts/portable.txt $app

    $setup = Join-Path $release "alkaline-$version-setup.exe"
    $zip = Join-Path $release "alkaline-$version-portable-win64.zip"
    Copy-Item (Join-Path $out "bundle/nsis/alkaline_${version}_x64-setup.exe") $setup -Force

    # Compress-Archive of Windows PowerShell 5 writes backslashes, which other programs don't understand.
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    if (Test-Path $zip) { Remove-Item $zip }
    $archive = [IO.Compression.ZipFile]::Open($zip, 'Create')
    try {
        foreach ($f in Get-ChildItem $app -Recurse -File | Sort-Object FullName) {
            $name = 'alkaline/' + $f.FullName.Substring($app.Length + 1).Replace('\', '/')
            [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, $f.FullName, $name, 'Optimal') | Out-Null
        }
    } finally { $archive.Dispose() }

    # A file of settings in the package would skip the Setup Wizard for everybody.
    Step 'Contents of the portable' {
        $archive = [IO.Compression.ZipFile]::OpenRead($zip)
        $names = @($archive.Entries | ForEach-Object { $_.FullName })
        $archive.Dispose()
        foreach ($need in 'alkaline/alkaline.exe', 'alkaline/portable.txt', 'alkaline/README.txt', 'alkaline/LICENSES.txt') {
            if ($names -notcontains $need) { throw "$need is missing from the portable package." }
        }
        $extra = $names | Where-Object { $_ -match '^alkaline/data/|\.json$|\.bin$|\.log$' }
        if ($extra) { throw "The portable package has data in it: $($extra -join ', ')" }
        Write-Host "  $($names.Count) files, no settings"
    }

    # The format of sha256sum, so that `sha256sum -c SHA256SUMS.txt` also works.
    $lines = Get-Item $setup, $zip | ForEach-Object { '{0}  {1}' -f (Get-Sha256 $_.FullName), $_.Name }
    [IO.File]::WriteAllText($sums, (($lines -join "`n") + "`n"), $utf8)
    Step 'Checksums' {
        foreach ($line in [IO.File]::ReadAllLines($sums)) {
            $hash, $name = $line -split '  ', 2
            if ((Get-Sha256 (Join-Path $release $name)) -ne $hash) { throw "The checksum of $name does not match." }
            Write-Host "  $name OK"
        }
    }

    Write-Host ''
    Write-Host ("Done in {0:n0} s, in the release folder:" -f $clock.Elapsed.TotalSeconds) -ForegroundColor Green
    Get-Item $setup, $zip, $sums | ForEach-Object { Write-Host ('  {0}  ({1:n1} MB)' -f $_.Name, ($_.Length / 1MB)) }
} finally {
    Pop-Location
}
