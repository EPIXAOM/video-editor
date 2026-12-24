# Downloads the pinned FFmpeg LGPL build into vendor/ffmpeg and verifies its hash.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$tag  = 'autobuild-2026-12-20-12-53'
$name = 'ffmpeg-n9.1-55-g7b14643730-win64-lgpl-shared-9.1'
$sha  = '8074ce9227bb7aed484dc2acba3973fcddab4fb37a7592facc4600ecae1f691b'
$root = Split-Path -Parent $PSScriptRoot
$vendor = Join-Path $root 'vendor'
$dest = Join-Path $vendor 'ffmpeg'
if (Test-Path (Join-Path $dest 'bin\ffmpeg.exe')) { "FFmpeg already present: $dest"; exit 0 }
New-Item -ItemType Directory -Force $vendor | Out-Null
$zip = Join-Path $vendor "$name.zip"
if (-not (Test-Path $zip)) {
  Invoke-WebRequest "https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/$tag/$name.zip" -OutFile $zip -UseBasicParsing
}
$actual = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
if ($actual -ne $sha) { throw "SHA-256 mismatch: expected $sha, got $actual. Delete $zip and retry." }
$tmp = Join-Path $vendor 'extract'
Expand-Archive $zip -DestinationPath $tmp -Force
Move-Item (Join-Path $tmp $name) $dest
Remove-Item $tmp -Recurse -Force
"FFmpeg installed: $dest"
