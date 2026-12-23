# Só lê. Mostra para onde foi o espaço do disco C:.
$ErrorActionPreference = 'SilentlyContinue'
function GB($n) { '{0,8:N2} GB' -f ($n / 1GB) }
"== discos"
Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=3' | ForEach-Object { "$($_.DeviceID) livre $(GB $_.FreeSpace) de $(GB $_.Size)" }
"== ligado desde: $((Get-CimInstance Win32_OperatingSystem).LastBootUpTime.ToString('s'))   agora: $((Get-Date).ToString('s'))"
"== arquivos do sistema na raiz"
Get-ChildItem C:\ -Force -File | Sort-Object Length -Descending | Select-Object -First 12 | ForEach-Object { "$(GB $_.Length)  $($_.Name)  criado $($_.CreationTime.ToString('s'))  alterado $($_.LastWriteTime.ToString('s'))" }
Get-CimInstance Win32_PageFileUsage | ForEach-Object { "paginacao: $($_.Name) tamanho $($_.AllocatedBaseSize) MB, em uso $($_.CurrentUsage) MB, pico $($_.PeakUsage) MB" }
"gerenciado pelo Windows: $((Get-CimInstance Win32_ComputerSystem).AutomaticManagedPagefile)"
"== pastas suspeitas"
$u = $env:USERPROFILE; $l = $env:LOCALAPPDATA; $a = $env:APPDATA
$fixed = @(
  'C:\Windows.old', 'C:\$WINDOWS.~BT', 'C:\$Windows.~WS', 'C:\$WinREAgent', 'C:\$GetCurrent', 'C:\$Recycle.Bin', 'C:\ESD', 'C:\System Volume Information',
  'C:\Windows\SoftwareDistribution', 'C:\Windows\Temp', 'C:\Windows\Minidump', 'C:\Windows\LiveKernelReports', 'C:\Windows\Logs', 'C:\Windows\Installer', 'C:\Windows\WinSxS',
  'C:\ProgramData\Microsoft\Windows\WER', 'C:\ProgramData\NVIDIA Corporation', 'C:\ProgramData\Package Cache',
  $env:TEMP, "$env:TEMP\alkaline-val", "$a\alkaline", "$l\app.alkaline.desktop",
  "$u\.cargo", "$u\.rustup", "$l\npm-cache", "$a\npm", "$l\pip", "$l\uv", "$u\.cache", "$u\.nuget", "$u\.gradle", "$l\ms-playwright",
  "$u\.claude", "$a\Claude", "$l\AnthropicClaude", "$l\Docker", "$l\wsl", "$l\CrashDumps", "$l\NVIDIA", "$l\D3DSCache", "$l\Microsoft\Windows\WER",
  "$u\Downloads", "$u\Desktop", "$u\Documents", "$u\Videos", "$u\Pictures", "$u\OneDrive", "$u\.antigravity", "$a\Antigravity", "$l\Programs"
)
$claude = Get-ChildItem "$l\Packages" -Directory | Where-Object { $_.Name -match 'Claude|Anthropic|Ubuntu|Debian|WSL|CanonicalGroup' } | ForEach-Object FullName
function Size($p) {
  $n = 0; $d = New-Object 'System.Collections.Generic.Stack[string]'; $d.Push($p)
  while ($d.Count) {
    $c = $d.Pop()
    try {
      $i = New-Object System.IO.DirectoryInfo $c
      foreach ($f in $i.EnumerateFiles()) { $n += $f.Length }
      foreach ($s in $i.EnumerateDirectories()) { if (-not ($s.Attributes -band [IO.FileAttributes]::ReparsePoint)) { $d.Push($s.FullName) } }
    } catch { }
  }
  $n
}
($fixed + $claude) | Where-Object { $_ -and (Test-Path -LiteralPath $_) } | ForEach-Object {
  $s = Size $_; $t = (Get-Item -LiteralPath $_ -Force)
  [pscustomobject]@{ n = $s; line = "$(GB $s)  $_  (criada $($t.CreationTime.ToString('s')))" }
} | Sort-Object n -Descending | ForEach-Object line
"== discos virtuais"
Get-ChildItem $l, $a, "$u\.docker" -Recurse -Force -Include *.vhdx, *.vhd, *.vmdk, *.img, *.qcow2, *.iso -File | Sort-Object Length -Descending | Select-Object -First 10 | ForEach-Object { "$(GB $_.Length)  $($_.FullName)  criado $($_.CreationTime.ToString('s'))  alterado $($_.LastWriteTime.ToString('s'))" }
"== atualizacoes recentes"
Get-HotFix | Sort-Object InstalledOn -Descending | Select-Object -First 6 | ForEach-Object { "$($_.HotFixID) $($_.Description) $($_.InstalledOn)" }
