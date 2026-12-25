# Builds OxyVibe-Installer.exe, the single file given to users.
#   .\release.ps1            the app only
#   .\release.ps1 -Engine    the audio engine too (users then hear a short cut
#                            when they update: only when the engine changed)
param([switch]$Engine, [string]$Out = "$PSScriptRoot\dist")
$ErrorActionPreference = 'Stop'
$cargo = "$env:USERPROFILE\.cargo\bin\cargo.exe"
# No folder names of this computer inside the programs.
$env:CARGO_ENCODED_RUSTFLAGS = @(
    '-C', 'target-feature=+crt-static',
    "--remap-path-prefix=$env:USERPROFILE\.cargo=cargo",
    "--remap-path-prefix=$env:USERPROFILE\.rustup=rustup",
    "--remap-path-prefix=$PSScriptRoot=oxyvibe"
) -join [char]0x1f
if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = "$env:TEMP\oxyvibe-release" }
$release = "$env:CARGO_TARGET_DIR\release"

function Invoke-Cargo {
    # Cargo writes its progress on the error output: not a failure.
    $ErrorActionPreference = 'Continue'
    Push-Location $PSScriptRoot
    & $cargo @args
    $code = $LASTEXITCODE
    Pop-Location
    if ($code -ne 0) { throw "cargo $args failed ($code)" }
}

if ($Engine) {
    Invoke-Cargo build --release --locked -p oxyvibe-apo
    Copy-Item "$release\oxyvibe_apo.dll" "$PSScriptRoot\crates\app\assets\oxyvibe_apo.dll" -Force
}
Invoke-Cargo build --release --locked -p oxyvibe
New-Item -ItemType Directory -Force $Out | Out-Null
$file = Join-Path $Out 'OxyVibe-Installer.exe'
Copy-Item "$release\oxyvibe.exe" $file -Force

# Nothing personal may leave this computer.
$text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($file))
if ($text -match [regex]::Escape($env:USERPROFILE)) { throw 'A personal folder name is inside the program.' }
'{0}  {1:N1} MB  sha256 {2}' -f $file, ((Get-Item $file).Length / 1MB), (Get-FileHash $file).Hash.ToLower()
