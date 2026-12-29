<#
.SYNOPSIS
Builds, packages and signs a Pigment Studio release. See docs/RELEASING.md.
.EXAMPLE
powershell -ExecutionPolicy Bypass -File scripts\release.ps1 -Key D:\keys\pigment-studio.key -OpensPaintingsFrom 0.5.0
#>
param(
    # The password-protected secret key made by `pigment-release keygen`.
    [Parameter(Mandatory)] [string] $Key,
    # The oldest version whose saved paintings this release can open.
    [Parameter(Mandatory)] [string] $OpensPaintingsFrom,
    # Also upload everything to GitHub as a draft, which nobody else can see.
    [switch] $Draft
)

$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)

function Invoke-Checked([string] $Program, [string[]] $Arguments) {
    # Cargo writes progress to stderr, which is not an error when output is logged.
    $ErrorActionPreference = 'Continue'
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Program $($Arguments[0]) failed." }
}

if (-not (Test-Path -LiteralPath $Key)) { throw "The key file $Key was not found." }
$Key = (Resolve-Path -LiteralPath $Key).Path
if ($env:PIGMENT_UPDATE_TEST_KEY) { throw 'Clear PIGMENT_UPDATE_TEST_KEY first. It makes trial builds only.' }
if (git status --porcelain) { throw 'Commit or set aside your changes first, so the release matches a commit.' }
$version = [regex]::Match((Get-Content -Raw Cargo.toml), '(?m)^version = "([^"]+)"').Groups[1].Value
$tag = "v$version"
$published = git ls-remote --tags origin "refs/tags/$tag"
if ($LASTEXITCODE -ne 0) { throw 'Could not reach GitHub to check for an existing release.' }
if ($published) { throw "$tag is already published. Raise the version in Cargo.toml." }

# The notes are this version's section of the changelog.
$changelog = Get-Content -Raw -Encoding UTF8 CHANGELOG.md
$section = [regex]::Match($changelog, "(?ms)^## \[$([regex]::Escape($version))\][^\n]*\n(.*?)(?=^## \[|\z)")
if (-not $section.Success) { throw "CHANGELOG.md has no section for $version." }

$out = "release\$tag"
if (Test-Path $out) { throw "$out already exists. Move it away to build this version again." }
$files = "$out\files"
New-Item -ItemType Directory -Force "$files\docs", "$files\demos" | Out-Null
$notes = "$out\notes.md"
[IO.File]::WriteAllText((Join-Path $PWD $notes), $section.Groups[1].Value.Trim() + "`n")

Invoke-Checked cargo @('build', '--release', '--locked')
Copy-Item target\release\pigment-studio-ink.exe, README.md, CHANGELOG.md, LICENSE $files
# Compiled shaders, so the first start after an update is as quick as later ones.
# Studio is a window program: only waiting for the process makes PowerShell wait for it.
$compile = Start-Process target\release\pigment-studio-ink.exe -ArgumentList '--compile-shaders', "$files\shaders" -Wait -PassThru -WindowStyle Hidden
if ($compile.ExitCode -ne 0 -or -not (Get-ChildItem "$files\shaders\*.dxbc")) { throw 'Compiling the shaders failed.' }
Copy-Item docs\QUICKSTART.md, docs\RECORDING_FORMAT.md, docs\recording-v1.schema.json, docs\PAINTING_GUIDE.md, docs\BATCH_PRODUCTION.md, docs\AGENT_TOOLS.md, docs\PROCEDURAL_PAINTING.md, docs\PRODUCTION_ANIMATION.md "$files\docs"
Copy-Item -Recurse demos\recipes "$files\demos"
Copy-Item .claude\skills\pigment\scripts\quickstart.py "$files\demos"
Copy-Item demos\studio-essentials-mixing-matrix.pigment "$files\demos"

$tool = @('run', '--quiet', '--locked', '-p', 'pigment-update', '--features', 'release-tool', '--bin', 'pigment-release', '--')
Invoke-Checked cargo ($tool + @('notices', "$files\THIRD-PARTY-NOTICES.txt"))
Invoke-Checked cargo ($tool + @('package', '--version', $version, '--files', $files, '--out', $out,
    '--notes', $notes, '--opens-paintings-from', $OpensPaintingsFrom, '--key', $Key))

$package = "$out\pigment-studio-$tag-windows-x64.zip"
$assets = @($package, "$package.sha256", "$out\pigment-studio-update.json", "$out\pigment-studio-update.json.minisig")
if ($Draft) {
    $commit = git rev-parse HEAD
    if (-not (git branch -r --contains $commit)) { throw 'Push this commit to GitHub before making the draft.' }
    Invoke-Checked gh (@('release', 'create', $tag) + $assets + @('--draft', '--target', $commit,
        '--title', "Pigment Studio $version", '--notes-file', $notes))
    Write-Host "Draft ready. Nobody receives $version until you publish it on GitHub."
} else {
    Write-Host "Ready in $out. Nothing was uploaded."
}
