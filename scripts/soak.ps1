# Plays the preview test for a long time and samples memory of the app and its WebView2 children.
param([int]$Seconds = 600, [string]$Out = 'bench-out\soak')
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path -Parent $PSScriptRoot)
New-Item -ItemType Directory -Force (Split-Path $Out) | Out-Null
$app = Start-Process 'target\release\video-editor.exe' -ArgumentList '--bench', "$Out.json", '--bench-seconds', $Seconds -PassThru
$rows = @()
$clock = [Diagnostics.Stopwatch]::StartNew()
while (-not $app.HasExited) {
  $all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, Name, PrivatePageCount
  $ids = @($app.Id)
  do { $n = $ids.Count; $ids += @($all | Where-Object { $ids -contains $_.ParentProcessId -and $ids -notcontains $_.ProcessId } | ForEach-Object ProcessId) } while ($ids.Count -gt $n)
  $mine = $all | Where-Object { $ids -contains $_.ProcessId }
  $mb = { param($f) [math]::Round((($mine | Where-Object $f | Measure-Object PrivatePageCount -Sum).Sum) / 1MB, 1) }
  $rows += [pscustomobject]@{ Second = [int]$clock.Elapsed.TotalSeconds; AppMB = (& $mb { $_.Name -eq 'video-editor.exe' }); WebViewMB = (& $mb { $_.Name -eq 'msedgewebview2.exe' }); FfmpegMB = (& $mb { $_.Name -eq 'ffmpeg.exe' }) }
  Start-Sleep -Seconds 10
}
$rows | Export-Csv "$Out.csv" -NoTypeInformation -Encoding utf8
$rows | Format-Table -AutoSize
