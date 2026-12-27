<#
  Tests the installer on the validation PC and leaves Windows as it was.
    powershell -ExecutionPolicy Bypass -File scripts\hw\installer.ps1 -Setup release\alkaline-1.0.0-setup.exe -AllowChanges [-Out folder] [-Quiet]
  Installing creates shortcuts and an entry in the list of programs, so it takes -AllowChanges and the go-ahead of the owner of the PC.
  The data of the app stays in the output folder: the person's own data isn't touched, apart from
  the cache of the interface (%LOCALAPPDATA%\app.alkaline.desktop), which every copy of the app shares. With -Quiet, no window shows up.
  With -From and the installer of an older version, it also tests the update from that version.
#>
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Setup, [string]$From, [string]$Out = "$env:TEMP\alkaline-val\installer", [switch]$Quiet, [switch]$AllowChanges)

$ErrorActionPreference = 'Stop'
if (-not $AllowChanges) { Write-Host 'Nothing done: installing changes Windows. Ask the owner of the PC and add -AllowChanges.'; exit 2 }
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$Setup = (Resolve-Path $Setup).Path
if ($From) { $From = (Resolve-Path $From).Path }
New-Item $Out -ItemType Directory -Force | Out-Null
$Out = (Resolve-Path $Out).Path
$env:ALKALINE_DATA_DIR = Join-Path $Out 'data'
New-Item $env:ALKALINE_DATA_DIR -ItemType Directory -Force | Out-Null
$config = Join-Path $env:ALKALINE_DATA_DIR 'config.json'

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
using System.Text.RegularExpressions;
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
    // Visible window whose whole title matches this pattern, of any process (0) or only of this one.
    public static IntPtr Titled(string title, int process) {
        IntPtr found = IntPtr.Zero;
        EnumWindows(delegate(IntPtr h, IntPtr p) {
            var s = new StringBuilder(200);
            int pid;
            GetWindowText(h, s, 200);
            GetWindowThreadProcessId(h, out pid);
            if (IsWindowVisible(h) && Regex.IsMatch(s.ToString().Trim(), "^(" + title + ")$") && (process == 0 || pid == process)) found = h;
            return found == IntPtr.Zero;
        }, IntPtr.Zero);
        return found;
    }
}
'@
[void][Win]::SetProcessDPIAware()

function Check([string]$What, $Ok, [string]$More = '') {
    if (-not $Ok) { $script:failed++ }
    Write-Host ('{0} {1}{2}' -f $(if ($Ok) { 'ok    ' } else { 'FAILED' }), $What, $(if ($More) { " | $More" }))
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
# By the title: the app also has helper windows, and Windows may point to one of them as the main one.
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
    # Without reading the Handle here, PowerShell 5 doesn't keep the exit code.
    $null = $p.Handle
    $p.WaitForExit()
    '{0} in {1:n1} s' -f $p.ExitCode, $t.Elapsed.TotalSeconds
}
function Ask([string]$Arguments) {
    $f = Join-Path $Out 'cli.txt'
    $p = Start-Process $exe -ArgumentList "--cli $Arguments" -RedirectStandardOutput $f -NoNewWindow -PassThru
    $null = $p.Handle
    if (-not $p.WaitForExit(60000)) { $p.Kill(); return 'no answer in 60 s' }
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
    Write-Host "       picture $Name.png, $($b.Width)x$($b.Height)"
}
# The installer follows the language of Windows: Portuguese in Brazil, English everywhere else.
# The dots stand for accented letters: PowerShell 5 only reads them right in files with a BOM.
$titles = if ((Get-UICulture).Name -like 'pt*') { @{ install = 'Instala..o do alkaline'; remove = 'Desinstala..o do alkaline' } }
          else { @{ install = 'alkaline Setup'; remove = 'alkaline Uninstall' } }
function Remove-Quietly {
    $parts = (Get-ItemProperty $key).QuietUninstallString -split '" '
    Write-Host "       exit code $(Run $parts[0].Trim('"') $parts[1])"
    Check 'folder removed' (Until 20 { -not (Test-Path $dir) })
    Start-Sleep 1
    Check 'Windows the same as before' ((State) -eq $before)
}
function Window-Of([string]$Title) { $h = [Win]::Titled($Title, 0); if ($h -ne 0) { $h } }
function Press([IntPtr]$Window) { [void][Win]::PostMessage($Window, 0x111, [IntPtr]1, [Win]::GetDlgItem($Window, 1)) }

if ((Test-Path $dir) -or (Test-Path $key) -or (Get-Process alkaline -ErrorAction SilentlyContinue)) {
    throw 'There is already an alkaline installed or open on this PC. Nothing was done.'
}
$before = State
# Straight to the dashboard: the Setup Wizard is checked at the end, on a fresh installation.
Set-Content $config '{"onboarding_completed":true}' -Encoding ASCII

if ($From) {
    Write-Host '== Update from an older version'
    Check 'older installer' ((Run $From '/S') -match '^0 ')
    $older = (Get-ItemProperty $key).DisplayVersion
    Write-Host "       $(Ask 'app.setAutostart {\"mode\":\"normal\"}')"
    Write-Host "       $(Ask 'optimizer.set {\"tweaks\":[\"disable_game_dvr\"],\"on\":true}')"
    $changed = State
    Check 'the older version changed Windows' ($changed -match 'AppCaptureEnabled\s+REG_DWORD\s+0x0')
    $r = Run $Setup '/S'
    Check 'installer' ($r -match '^0 ') "exit code $r"
    $newer = (Get-ItemProperty $key).DisplayVersion
    Check 'updated' ($newer -ne $older -and (Ask 'app.info').Contains("`"$newer`"")) "$older -> $newer"
    Check 'its changes are still in effect' ((State) -eq $changed)
    Remove-Quietly
    Check 'data preserved' (Test-Path "$env:ALKALINE_DATA_DIR\rollback_history.json")
    # What comes next is a first installation.
    Remove-Item "$env:ALKALINE_DATA_DIR\*" -Recurse
    Set-Content $config '{"onboarding_completed":true}' -Encoding ASCII
}

Write-Host '== Silent installation'
$r = Run $Setup '/S'
Check 'installer' ($r -match '^0 ') "exit code $r"
$files = @(Get-ChildItem $dir -Recurse -File)
Check 'files' ($files.Count -ge 5 -and (Test-Path $exe) -and (Test-Path "$dir\uninstall.exe")) "$($files.Count) files, $([math]::Round(($files | Measure-Object Length -Sum).Sum / 1MB, 1)) MB"
$info = Get-ItemProperty $key
Check 'registry' ($info.DisplayName -eq 'alkaline' -and $info.InstallLocation -eq $dir) "$($info.DisplayName) $($info.DisplayVersion), $([math]::Round($info.EstimatedSize / 1KB, 1)) MB"
$shell = New-Object -ComObject WScript.Shell
foreach ($l in $desktop, $menu) { Check "shortcut $(Split-Path (Split-Path $l) -Leaf)" ((Test-Path $l) -and $shell.CreateShortcut($l).TargetPath -eq $exe) }
Check 'the app answers' ((Ask 'app.info') -match '"display":\s*"alkaline ')
Write-Host "       sensor sources: $(Ask 'sensors.providers --warm 6')"

Write-Host '== Changes that the removal has to undo'
Write-Host "       $(Ask 'app.setAutostart {\"mode\":\"normal\"}')"
Write-Host "       $(Ask 'optimizer.set {\"items\":[{\"id\":\"disable_game_dvr\",\"value\":\"on\"}]}')"
Check 'the app wrote the startup entry' ((Values 'HKCU\Software\Microsoft\Windows\CurrentVersion\Run') -match 'alkaline')

if (-not $Quiet) {
    Write-Host '== Update on top, with the app open'
    Start-Process $exe
    $w = Until 20 { AppWindow }
    Check 'the window of the app opened' $w
    if ($w) { Start-Sleep 4; Picture $w 'app-installed' }
}
Remove-Item $desktop
$r = Run $Setup '/S'
Check 'installer on top' ($r -match '^0 ') "exit code $r"
Check 'the open version was closed' (-not (Running))
Check 'a deleted shortcut stays deleted' (-not (Test-Path $desktop))
Check 'the changes are still in effect' ((Values 'HKCU\Software\Microsoft\Windows\CurrentVersion\Run') -match 'alkaline')

Write-Host '== Silent removal'
Remove-Quietly
Check 'data preserved' (Test-Path "$env:ALKALINE_DATA_DIR\rollback_history.json")

if (-not $Quiet) {
    Write-Host '== With windows'
    # A fresh installation: the Setup Wizard has to open.
    Remove-Item $config -ErrorAction SilentlyContinue
    $t = [Diagnostics.Stopwatch]::StartNew()
    Start-Process $Setup
    $w = Until 10 { Window-Of $titles.install }
    if ($w) { Picture $w 'installing' }
    $w = Until 40 { AppWindow }
    Check 'the app opens by itself at the end' $w ('{0:n1} s from the click to the window' -f $t.Elapsed.TotalSeconds)
    Start-Sleep 3
    if ($w) { Picture $w 'setup-wizard' }
    Start-Process "$dir\uninstall.exe"
    $w = Until 10 { Window-Of $titles.remove }
    Check 'removal window' $w
    if ($w) {
        Start-Sleep -Milliseconds 600
        Picture $w 'remove-options'
        Press $w
        Check 'folder removed' (Until 25 { -not (Test-Path $dir) })
        Start-Sleep 1
        Picture $w 'remove-end'
        Press $w
    }
    Check 'the app was closed' (-not (Running))
    Start-Sleep 1
    Check 'Windows the same as before' ((State) -eq $before)
}
if ((State) -ne $before) {
    Set-Content (Join-Path $Out 'before.txt') $before -Encoding UTF8
    Set-Content (Join-Path $Out 'after.txt') (State) -Encoding UTF8
}
Write-Host $(if ($script:failed) { "$script:failed failed" } else { 'all good' })
exit [int]($script:failed -gt 0)
