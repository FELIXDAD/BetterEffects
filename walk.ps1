# The guide's 3.2 as a person does it: a real window of PowerShell, the commands typed one after the other, a picture after each.
$ErrorActionPreference = 'Continue'; Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$out = "$env:GITHUB_WORKSPACE\out"; New-Item -ItemType Directory -Force $out, C:\try | Out-Null; Copy-Item -Recurse "$env:GITHUB_WORKSPACE\guide\docs\plugins\samples\*" C:\try
function Shot($n) { $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $i = New-Object System.Drawing.Bitmap $b.Width, $b.Height; $g = [System.Drawing.Graphics]::FromImage($i); $g.CopyFromScreen(0, 0, 0, 0, $i.Size); $i.Save("$out\$n.png") }
$p = Start-Process powershell -WorkingDirectory C:\try -ArgumentList '-NoLogo' -WindowStyle Maximized -PassThru; Start-Sleep 5
$w = New-Object -ComObject WScript.Shell; $w.AppActivate($p.Id) | Out-Null; Start-Sleep 1
$lines = @('function bae { [Console]::OutputEncoding = [Text.Encoding]::UTF8; & "C:\BAE\bae.exe" @args | Out-Host }', 'bae --version', 'bae plugin check soft-tint', 'bae plugin pack soft-tint', 'bae plugin install com.example.soft-tint-1.0.0.baeplugin', 'bae plugin remove com.example.soft-tint',
  '$env:BAE_LANG = "zh"', 'bae plugin check nothing-here', 'bae plugin pack number-layers', 'bae plugin install com.example.number-layers-1.0.0.baeplugin')
$n = 0; foreach ($l in $lines) { $n++; [System.Windows.Forms.SendKeys]::SendWait(($l -replace '([+^%~(){}\[\]])', '{$1}') + '{ENTER}'); Start-Sleep 3; Shot ("{0:d2}" -f $n) }
Get-ChildItem C:\try | Format-Table Name, Length | Out-String
