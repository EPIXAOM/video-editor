# Runs every automated check. Stops at the first failure.
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path -Parent $PSScriptRoot)
function Invoke-Step([string]$Name, [scriptblock]$Body) {
  Write-Host "== $Name"
  & $Body
  if ($LASTEXITCODE -ne 0) { Write-Host "FAILED: $Name"; exit 1 }
}
Invoke-Step 'typecheck'     { npm run --silent typecheck -w frontend }
Invoke-Step 'frontend test' { npm run --silent test -w frontend }
Invoke-Step 'frontend build'{ npm run --silent build -w frontend }
Invoke-Step 'rustfmt'       { cargo fmt --all --check }
Invoke-Step 'clippy'        { cargo clippy --workspace --all-targets --quiet -- -D warnings }
Invoke-Step 'rust test'     { cargo test --workspace --quiet }
Invoke-Step 'licenses'      { cargo deny --log-level error check }
Write-Host 'ALL CHECKS PASSED'
