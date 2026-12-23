<#
  Testa o instalador no PC de validação e deixa o Windows como estava.
    powershell -ExecutionPolicy Bypass -File scripts\hw\instalador.ps1 -Setup release\alkaline-1.0.0-instalador.exe [-Out pasta] [-Quiet]
  Os dados do app ficam na pasta de saída: os da pessoa não são tocados. Com -Quiet nenhuma janela aparece.
#>
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Setup, [string]$Out = "$env:TEMP\alkaline-val\instalador", [switch]$Quiet)

$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$Setup = (Resolve-Path $Setup).Path
New-Item $Out -ItemType Directory -Force | Out-Null
$Out = (Resolve-Path $Out).Path
$env:ALKALINE_DATA_DIR = Join-Path $Out 'dados'

$dir = "$env:LOCALAPPDATA\Programs\alkaline"
$exe = "$dir\alkaline.exe"
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\alkaline'
$desktop = Join-Path ([Environment]::GetFolderPath('Desktop')) 'alkaline.lnk'
$menu = Join-Path ([Environment]::GetFolderPath('Programs')) 'alkaline.lnk'
$script:failed = 0

Add-Type -AssemblyName System.Drawing
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class Win {
    public struct RECT { public int L, T, R, B; }
    delegate bool Each(IntPtr h, IntPtr p);
    [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr p);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out int pid);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint f);
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr h, int id);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    // Janela visível com este título, de qualquer processo (0) ou só deste.
    public static IntPtr Titled(string title, int process) {
        IntPtr found = IntPtr.Zero;
        EnumWindows(delegate(IntPtr h, IntPtr p) {
            var s = new StringBuilder(200);
            int pid;
            GetWindowText(h, s, 200);
            GetWindowThreadProcessId(h, out pid);
            if (IsWindowVisible(h) && s.ToString().Trim() == title && (process == 0 || pid == process)) found = h;
            return found == IntPtr.Zero;
        }, IntPtr.Zero);
        return found;
    }
}
'@
[void][Win]::SetProcessDPIAware()

function Check([string]$What, $Ok, [string]$More = '') {
    if (-not $Ok) { $script:failed++ }
    Write-Host ('{0} {1}{2}' -f $(if ($Ok) { 'ok    ' } else { 'FALHOU' }), $What, $(if ($More) { " | $More" }))
}
function Values([string]$Path) { (cmd /c "reg query $Path 2>nul" | Sort-Object) -join "`n" }
function State {
    @(
        Values 'HKCU\Software\Microsoft\Windows\CurrentVersion\Run'
        Values 'HKCU\Software\Microsoft\Windows\CurrentVersion\GameDVR'
        Values 'HKCU\System\GameConfigStore'
        Values 'HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall'
        (Get-ChildItem (Split-Path $desktop), (Split-Path $menu) -Filter *.lnk | ForEach-Object FullName | Sort-Object) -join "`n"
        (Get-ChildItem "$env:LOCALAPPDATA\Programs" -ErrorAction SilentlyContinue | ForEach-Object Name | Sort-Object) -join "`n"
    ) -join "`n----`n"
}
function Running { @(Get-Process alkaline -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }) }
# Pelo título: o app tem também janelas auxiliares, e o Windows pode apontar uma delas como a principal.
function AppWindow { Running | ForEach-Object { [Win]::Titled('alkaline', $_.Id) } | Where-Object { $_ -ne 0 } | Select-Object -First 1 }
function Until([int]$Seconds, [scriptblock]$Ready) {
    $t = [Diagnostics.Stopwatch]::StartNew()
    while ($t.Elapsed.TotalSeconds -lt $Seconds) {
        $r = & $Ready
        if ($r) { return $r }
        Start-Sleep -Milliseconds 100
    }
}
function Run([string]$File, [string]$Arguments) {
    $t = [Diagnostics.Stopwatch]::StartNew()
    $p = Start-Process $File -ArgumentList $Arguments -PassThru
    # Sem ler o Handle aqui, o PowerShell 5 não guarda o código de saída.
    $null = $p.Handle
    $p.WaitForExit()
    '{0} em {1:n1} s' -f $p.ExitCode, $t.Elapsed.TotalSeconds
}
function Ask([string]$Arguments) {
    $f = Join-Path $Out 'cli.txt'
    $p = Start-Process $exe -ArgumentList "--cli $Arguments" -RedirectStandardOutput $f -NoNewWindow -PassThru
    $null = $p.Handle
    if (-not $p.WaitForExit(60000)) { $p.Kill(); return 'sem resposta em 60 s' }
    (Get-Content $f -Raw -Encoding UTF8) -replace '\s+', ' '
}
function Picture([IntPtr]$Window, [string]$Name) {
    $r = New-Object Win+RECT
    [void][Win]::GetWindowRect($Window, [ref]$r)
    if ($r.R -le $r.L) { return }
    $b = New-Object Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T)
    $g = [Drawing.Graphics]::FromImage($b)
    $dc = $g.GetHdc()
    [void][Win]::PrintWindow($Window, $dc, 2)
    $g.ReleaseHdc($dc)
    $b.Save((Join-Path $Out "$Name.png"))
    Write-Host "       imagem $Name.png, $($b.Width)x$($b.Height)"
}
function Press([IntPtr]$Window) { [void][Win]::PostMessage($Window, 0x111, [IntPtr]1, [Win]::GetDlgItem($Window, 1)) }

if ((Test-Path $dir) -or (Test-Path $key) -or (Get-Process alkaline -ErrorAction SilentlyContinue)) {
    throw 'Já existe um alkaline instalado ou aberto neste PC. Nada foi feito.'
}
$before = State

Write-Host '== Instalação em silêncio'
$r = Run $Setup '/S'
Check 'instalador' ($r -match '^0 ') "código $r"
$files = @(Get-ChildItem $dir -Recurse -File)
Check 'arquivos' ($files.Count -ge 5 -and (Test-Path $exe) -and (Test-Path "$dir\uninstall.exe")) "$($files.Count) arquivos, $([math]::Round(($files | Measure-Object Length -Sum).Sum / 1MB, 1)) MB"
$info = Get-ItemProperty $key
Check 'registro' ($info.DisplayName -eq 'alkaline' -and $info.InstallLocation -eq $dir) "$($info.DisplayName) $($info.DisplayVersion), $([math]::Round($info.EstimatedSize / 1KB, 1)) MB"
$shell = New-Object -ComObject WScript.Shell
foreach ($l in $desktop, $menu) { Check "atalho $(Split-Path (Split-Path $l) -Leaf)" ((Test-Path $l) -and $shell.CreateShortcut($l).TargetPath -eq $exe) }
Check 'app responde' ((Ask 'app.info') -match '"version"')
Write-Host "       fontes de sensores: $(Ask 'sensors.providers --warm 6')"

Write-Host '== Ajustes que a remoção precisa desfazer'
Write-Host "       $(Ask 'app.setAutostart {\"mode\":\"normal\"}')"
Write-Host "       $(Ask 'optimizer.set {\"tweaks\":[\"disable_game_dvr\"],\"on\":true}')"
Check 'o app escreveu a entrada de inicialização' ((Values 'HKCU\Software\Microsoft\Windows\CurrentVersion\Run') -match 'alkaline')

if (-not $Quiet) {
    Write-Host '== Atualização por cima, com o app aberto'
    Start-Process $exe
    $w = Until 20 { AppWindow }
    Check 'janela do app abriu' $w
    if ($w) { Start-Sleep 4; Picture $w 'app-instalado' }
}
Remove-Item $desktop
$r = Run $Setup '/S'
Check 'instalador por cima' ($r -match '^0 ') "código $r"
Check 'a versão aberta foi fechada' (-not (Running))
Check 'atalho apagado continua apagado' (-not (Test-Path $desktop))
Check 'os ajustes continuam valendo' ((Values 'HKCU\Software\Microsoft\Windows\CurrentVersion\Run') -match 'alkaline')

Write-Host '== Remoção em silêncio'
$parts = $info.QuietUninstallString -split '" '
Write-Host "       código $(Run $parts[0].Trim('"') $parts[1])"
Check 'pasta removida' (Until 20 { -not (Test-Path $dir) })
Start-Sleep 1
Check 'Windows igual ao de antes' ((State) -eq $before)
Check 'dados preservados' (Test-Path "$env:ALKALINE_DATA_DIR\rollback_history.json")

if (-not $Quiet) {
    Write-Host '== Com janela'
    $t = [Diagnostics.Stopwatch]::StartNew()
    Start-Process $Setup
    $w = Until 10 { $h = [Win]::Titled('Instalação do alkaline', 0); if ($h -ne 0) { $h } }
    if ($w) { Picture $w 'instalando' }
    $w = Until 40 { AppWindow }
    Check 'o app abre sozinho no fim' $w ('{0:n1} s do clique até a janela' -f $t.Elapsed.TotalSeconds)
    Start-Sleep 3
    Start-Process "$dir\uninstall.exe"
    $w = Until 10 { $h = [Win]::Titled('Desinstalação do alkaline', 0); if ($h -ne 0) { $h } }
    Check 'janela de remoção' $w
    if ($w) {
        Start-Sleep -Milliseconds 600
        Picture $w 'remover-opcoes'
        Press $w
        Check 'pasta removida' (Until 25 { -not (Test-Path $dir) })
        Start-Sleep 1
        Picture $w 'remover-fim'
        Press $w
    }
    Check 'o app foi fechado' (-not (Running))
    Start-Sleep 1
    Check 'Windows igual ao de antes' ((State) -eq $before)
}
if ((State) -ne $before) {
    Set-Content (Join-Path $Out 'antes.txt') $before -Encoding UTF8
    Set-Content (Join-Path $Out 'depois.txt') (State) -Encoding UTF8
}
Write-Host $(if ($script:failed) { "$script:failed falharam" } else { 'tudo certo' })
exit [int]($script:failed -gt 0)
