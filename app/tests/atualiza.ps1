# O app se troca por uma versão mais nova e abre de novo. Usa a compilação de
# teste, que aceita um servidor local no lugar do GitHub.
param([string]$Exe, [string]$Saida)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Saida | Out-Null
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$dir = "$env:TEMP\atualiza"; New-Item -ItemType Directory -Force $dir | Out-Null
$eu = "$dir\ModpackMadness.exe"; $novo = "$dir\novo.exe"
Copy-Item $Exe $eu; Copy-Item $Exe $novo
Add-Content -Path $novo -Value 'mais novo' -NoNewline
$hash = (Get-FileHash $novo -Algorithm SHA256).Hash.ToLower()
$base = 'http://127.0.0.1:8765'
@"
[{"tag_name":"app","draft":false,"prerelease":false,"assets":[{"name":"ModpackMadness.exe","size":$((Get-Item $novo).Length),"digest":"sha256:$hash","browser_download_url":"$base/novo.exe"}]},
 {"tag_name":"v2.0","draft":false,"prerelease":false,"assets":[{"name":"Modpack-Madness.mrpack","size":1,"browser_download_url":"$base/x.mrpack"}]}]
"@ | Set-Content "$dir\api.json" -Encoding ascii
$srv = Start-Process python -ArgumentList '-m', 'http.server', '8765', '--bind', '127.0.0.1', '--directory', $dir -PassThru -WindowStyle Hidden
$env:MADNESS_API = "$base/api.json"
function Foto($nome) {
  $i = New-Object System.Drawing.Bitmap 1024, 768
  [System.Drawing.Graphics]::FromImage($i).CopyFromScreen(0, 0, 0, 0, $i.Size); $i.Save("$Saida\$nome.png")
}
try {
  # Na máquina do GitHub o servidor pode demorar a subir.
  foreach ($n in 1..30) { try { Invoke-WebRequest "$base/api.json" -TimeoutSec 5 | Out-Null; break } catch { Start-Sleep 1 } }
  $app = Start-Process $eu -PassThru; Start-Sleep 5; Foto 'atualiza-1-antes'
  # Pelo teclado: o foco anda por todos os controles até o link do app.
  foreach ($n in 1..5) { [System.Windows.Forms.SendKeys]::SendWait('{TAB}'); Start-Sleep -Milliseconds 200 }
  Foto 'atualiza-2-foco'
  [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
  if (-not $app.WaitForExit(20000)) { Foto 'atualiza-travado'; throw 'O app antigo não fechou' }
  Start-Sleep 6; Foto 'atualiza-3-depois'
  if ((Get-FileHash $eu -Algorithm SHA256).Hash.ToLower() -ne $hash) { throw 'O app não foi trocado' }
  foreach ($n in 1..20) { if (Test-Path "$dir\ModpackMadness.antigo") { Start-Sleep 1 } }
  if (Test-Path "$dir\ModpackMadness.antigo") { throw 'O app antigo não foi apagado' }
  $p = @(Get-Process ModpackMadness); if ($p.Count -ne 1) { throw "Apps abertos: $($p.Count)" }
  'Atualizou e reabriu.'
} finally {
  Get-Content "$env:LOCALAPPDATA\ModpackMadness\registro.txt" -ErrorAction Ignore
  Get-Process ModpackMadness -ErrorAction Ignore | Stop-Process
  Stop-Process -Id $srv.Id
}
