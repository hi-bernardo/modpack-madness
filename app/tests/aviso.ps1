# O aviso do Windows: agenda, avisa uma vez só, abre o app ao clicar e some com o modpack.
param([string]$Exe, [string]$Saida)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Saida | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
# O aviso usa uma cópia do app que não depende de onde ele foi baixado.
$fixa = "$env:LOCALAPPDATA\ModpackMadness\ModpackMadness.exe"
$dir = "$env:TEMP\aviso & teste"; New-Item -ItemType Directory -Force $dir | Out-Null
$eu = "$dir\ModpackMadness.exe"; Copy-Item $Exe $eu
$jogo = "$env:APPDATA\PrismLauncher\instances\ModpackMadness-NeoForge"
New-Item -ItemType Directory -Force "$jogo\.minecraft" | Out-Null
'{"versao":"v2.0","arquivos":{}}' | Set-Content "$jogo\.minecraft\.madness.json" -Encoding ascii
$base = 'http://127.0.0.1:8766'
@"
[{"tag_name":"v2.1","draft":false,"prerelease":false,"assets":[{"name":"Modpack-Madness.mrpack","size":1,"browser_download_url":"$base/x.mrpack"}]}]
"@ | Set-Content "$dir\api.json" -Encoding ascii
$srv = Start-Process python -ArgumentList '-m', 'http.server', '8766', '--bind', '127.0.0.1', '--directory', "`"$dir`"" -PassThru -WindowStyle Hidden
$registro = "$env:LOCALAPPDATA\ModpackMadness\registro.txt"
Remove-Item $registro -ErrorAction Ignore
function Foto($nome) {
  $i = New-Object System.Drawing.Bitmap 1024, 768
  [System.Drawing.Graphics]::FromImage($i).CopyFromScreen(0, 0, 0, 0, $i.Size); $i.Save("$Saida\$nome.png")
}
function Tarefa { Get-ScheduledTask ModpackMadness -ErrorAction Ignore }
function Verificar {
  $p = Start-Process $fixa -ArgumentList '--verificar' -PassThru
  if (-not $p.WaitForExit(60000)) { throw 'A verificação não terminou' }
}
function Avisos {
  # Só o PowerShell do Windows enxerga esta parte do sistema.
  powershell -NoProfile -Command "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null; @([Windows.UI.Notifications.ToastNotificationManager]::History.GetHistory('ModpackMadness')).Count"
}
try {
  foreach ($n in 1..30) { try { Invoke-WebRequest "$base/api.json" -TimeoutSec 5 | Out-Null; break } catch { Start-Sleep 1 } }

  $app = Start-Process $eu -PassThru
  foreach ($n in 1..20) { if (-not (Tarefa)) { Start-Sleep 1 } }
  if (-not (Tarefa)) { throw 'Não agendou' }
  Start-Sleep 2; Foto 'aviso-ligado'
  Stop-Process -Id $app.Id; $app.WaitForExit()
  if ((Tarefa).Actions[0].Execute.Trim('"') -ne $fixa) { throw 'A tarefa não usa a cópia fixa' }
  Remove-Item $eu

  # Pelo Agendador, com o GitHub de verdade.
  Start-ScheduledTask ModpackMadness; Start-Sleep 2
  foreach ($n in 1..30) { if ((Tarefa).State -eq 'Running') { Start-Sleep 1 } }
  $r = (Get-ScheduledTaskInfo ModpackMadness).LastTaskResult
  if ($r -ne 0) { throw "A tarefa terminou com $r" }

  $env:MADNESS_API = "$base/api.json"
  Remove-Item $registro -ErrorAction Ignore
  Verificar
  # O Windows do CI está em "não perturbe": o aviso fica na central, aberta com Win + N.
  Add-Type 'using System; using System.Runtime.InteropServices; public class T { [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, UIntPtr e); }'
  foreach ($k in @(0x5B, 0), @(0x4E, 0), @(0x4E, 2), @(0x5B, 2)) { [T]::keybd_event($k[0], 0, $k[1], [UIntPtr]::Zero) }
  Start-Sleep 4; Foto 'aviso'
  if ("$(Avisos)" -ne '1') { throw 'O aviso não chegou ao Windows' }
  Verificar
  $n = @(Select-String -Path $registro -SimpleMatch 'aviso: saiu v2.1').Count
  if ($n -ne 1) { throw "Avisou $n vezes" }

  Start-Process 'modpackmadness:'; Start-Sleep 5
  if (@(Get-Process ModpackMadness -ErrorAction Ignore).Count -ne 1) { throw 'Clicar no aviso não abriu o app' }
  Get-Process ModpackMadness | Stop-Process; Start-Sleep 1

  Remove-Item $jogo -Recurse -Force
  Verificar
  if (Tarefa) { throw 'A tarefa ficou depois de o modpack sair' }
  'Aviso certo.'
} finally {
  Get-Content $registro -ErrorAction Ignore
  Get-Process ModpackMadness -ErrorAction Ignore | Stop-Process
  Stop-Process -Id $srv.Id
  Remove-Item $jogo -Recurse -Force -ErrorAction Ignore
}
