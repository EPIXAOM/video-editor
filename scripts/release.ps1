# Builds the offline installer and the folder that runs without installing.
# The first run downloads NSIS and the WebView2 offline installer (about 300 MB).
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
node scripts/licenses.mjs
if ($LASTEXITCODE -ne 0) { exit 1 }
npx tauri build --config src-tauri/tauri.installer.conf.json
if ($LASTEXITCODE -ne 0) { exit 1 }
$setup = Get-ChildItem 'target\release\bundle\nsis\*-setup.exe' | Sort-Object LastWriteTime | Select-Object -Last 1

$out = Join-Path (Split-Path -Parent $root) 'video-editor-app'
$tools = Join-Path $out 'ffmpeg'
New-Item -ItemType Directory -Force $tools | Out-Null
Copy-Item 'target\release\video-editor.exe', 'dist\THIRD-PARTY.txt' $out -Force
Copy-Item 'vendor\ffmpeg\bin\*.dll', 'vendor\ffmpeg\bin\ffmpeg.exe', 'vendor\ffmpeg\bin\ffprobe.exe' $tools -Force
Copy-Item 'vendor\ffmpeg\LICENSE.txt' $tools -Force
$installer = Join-Path (Split-Path -Parent $root) $setup.Name
Copy-Item $setup.FullName $installer -Force
"Ready: $out"
"Ready: $installer ($([math]::Round($setup.Length / 1MB)) MB)"
