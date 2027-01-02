# Usa o app como um jogador num Windows sem nenhum launcher: clica em instalar,
# aceita instalar o launcher, espera o modpack inteiro e abre o jogo.
# Uso: tela.ps1 -Exe ModpackMadness.exe -Launcher prism|sk -Saida pasta
param([string]$Exe, [string]$Launcher, [string]$Saida)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Saida | Out-Null
Add-Type -AssemblyName System.Drawing, System.Windows.Forms, System.IO.Compression, System.IO.Compression.FileSystem
Add-Type @"
using System; using System.Runtime.InteropServices;
public class U {
  [StructLayout(LayoutKind.Sequential)] public struct P { public int X, Y; }
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref P p);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, UIntPtr e);
  [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint a, uint b, IntPtr c, uint d);
}
"@
# O Windows do CI vem com as animações desligadas.
[U]::SystemParametersInfo(0x1043, 0, [IntPtr]1, 0) | Out-Null
function Foto($nome) {
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $i = New-Object System.Drawing.Bitmap $b.Width, $b.Height
  [System.Drawing.Graphics]::FromImage($i).CopyFromScreen(0, 0, 0, 0, $i.Size)
  $i.Save("$Saida\$Launcher-$nome.png")
}
function Mirar($x, $y) {
  $e = [U]::GetDpiForWindow($app.MainWindowHandle) / 96
  $p = New-Object U+P; $p.X = $x * $e; $p.Y = $y * $e
  [U]::ClientToScreen($app.MainWindowHandle, [ref]$p) | Out-Null
  [U]::SetCursorPos($p.X, $p.Y) | Out-Null
  Start-Sleep -Milliseconds 400
}
function Clicar($x, $y) {
  Mirar $x $y
  [U]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 80
  [U]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 900
}
$registro = "$env:LOCALAPPDATA\ModpackMadness\registro.txt"
function Esperar($texto, $segundos) {
  $fim = (Get-Date).AddSeconds($segundos)
  while ((Get-Date) -lt $fim) {
    if ((Test-Path $registro) -and (Select-String -Path $registro -SimpleMatch $texto -Quiet)) { return }
    if ($app.HasExited) { throw "O app fechou sozinho esperando '$texto'" }
    Start-Sleep -Milliseconds 300
  }
  Foto 'travado'
  throw "Não apareceu '$texto' em $segundos s"
}

$pack = "$env:TEMP\teste.mrpack"
Remove-Item $pack -ErrorAction Ignore
$z = [System.IO.Compression.ZipFile]::Open($pack, 'Create')
[System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($z, "$PSScriptRoot\dados\modrinth.index.json", 'modrinth.index.json') | Out-Null
$z.Dispose()

$app = Start-Process $Exe -ArgumentList "`"$pack`"" -PassThru
try {
  Start-Sleep -Milliseconds 400; Foto '0-abrindo'; Start-Sleep 5; $app.Refresh()
  [U]::SetForegroundWindow($app.MainWindowHandle) | Out-Null
  if ($Launcher -eq 'sk') { Clicar 400 190 } else { Clicar 400 146 }
  Mirar 400 370; Foto '1-inicio'
  Clicar 400 370; Start-Sleep 1; Foto '2-falta-launcher'
  # Primeiro botão do aviso: instalar o launcher.
  [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
  Esperar 'Instalando o ' 90; Foto '3-instalando-launcher'
  Esperar 'arquivos' 240; Start-Sleep 4; Foto '4-baixando'
  Esperar 'fim: ' 420; Start-Sleep -Milliseconds 300; Foto '5-pronto'
  if (-not (Select-String -Path $registro -SimpleMatch 'fim: Ok(' -Quiet)) { throw 'A instalação falhou' }
  Start-Sleep 3
  $p = Start-Process $Exe -PassThru; $p.WaitForExit(5000) | Out-Null
  if (-not $p.HasExited) { throw 'Dois apps abertos ao mesmo tempo' }
  $app.Refresh(); $cpu = $app.TotalProcessorTime; Start-Sleep 5; $app.Refresh()
  "CPU com a janela em foco: {0:P1} de um núcleo; memória {1:N0} MB" -f (($app.TotalProcessorTime - $cpu).TotalSeconds / 5), ($app.PrivateMemorySize64 / 1MB)
  # O pacote do teste é velho perto do publicado: primeiro atualiza, depois joga.
  Clicar 400 370
  foreach ($n in 1..960) {
    if ($app.HasExited -or @(Select-String -Path $registro -SimpleMatch 'fim: ').Count -gt 1) { break }
    if ($n -gt 40 -and @(Select-String -Path $registro -SimpleMatch 'instalar: ').Count -lt 2) { break }
    Start-Sleep -Milliseconds 250
  }
  # Agora está pronto para jogar: a lhama canta.
  foreach ($n in 1..4) { if (-not $app.HasExited) { Foto "6-canto-$n"; Start-Sleep -Milliseconds 200 } }
  if (-not $app.HasExited) { Start-Sleep 3; Foto '6-atualizado'; Clicar 400 370 }
  if (-not $app.WaitForExit(15000)) { Foto 'travado'; throw 'O app não fechou ao jogar' }
  Start-Sleep 20; Foto '7-launcher'
  $nome = if ($Launcher -eq 'sk') { 'sklauncher|javaw' } else { 'prismlauncher' }
  if (-not (Get-Process | Where-Object Name -match $nome)) { throw 'O launcher não abriu' }
  if (-not (Get-ScheduledTask ModpackMadness -ErrorAction Ignore)) { throw 'O aviso de atualização não foi agendado' }
} finally {
  Get-Content $registro -ErrorAction Ignore
  if ($Launcher -eq 'prism') { Get-ChildItem "$env:APPDATA\PrismLauncher\logs" -ErrorAction Ignore | Select-Object -First 1 | Get-Content -Tail 40 }
  Stop-Process -Id $app.Id -ErrorAction Ignore
}
