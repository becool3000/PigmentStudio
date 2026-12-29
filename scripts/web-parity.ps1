param([string]$Channel = 'chrome')
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')
if (Get-Process pigment*,cargo -ErrorAction SilentlyContinue) { throw 'Close Pigment Studio and finish other builds first.' }
cargo test --locked dx12_web_parity -- --ignored
if ($LASTEXITCODE) { throw 'DX12 fixture failed' }
wasm-pack build crates/pigment-web --target web --no-typescript --no-pack --out-dir www/pkg --locked --target-dir ../../target/web
if ($LASTEXITCODE) { throw 'Browser build failed' }
node scripts/web-parity.cjs $Channel
if ($LASTEXITCODE) { throw 'Browser comparison failed' }
