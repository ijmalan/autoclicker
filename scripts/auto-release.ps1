param(
    [string]$Tag = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

$cargoPath = Join-Path $root "Cargo.toml"
$cargoText = Get-Content $cargoPath -Raw

if ($cargoText -notmatch '(?m)^version\s*=\s*"(\d+)\.(\d+)\.(\d+)"') {
    Write-Error "Tidak dapat menemukan baris version di Cargo.toml"
}

$curMajor = [int]$Matches[1]
$curMinor = [int]$Matches[2]
$curPatch = [int]$Matches[3]

if ([string]::IsNullOrWhiteSpace($Tag)) {
    $newVer = "$curMajor.$curMinor.$($curPatch + 1)"
    $Tag = "v$newVer"
    Write-Host "Auto-bump versi: $curMajor.$curMinor.$curPatch -> $newVer" -ForegroundColor Cyan
} else {
    if ($Tag -notmatch "^v(\d+\.\d+\.\d+)$") {
        Write-Error "Format tag harus seperti v1.0.1"
    }
    $newVer = $Matches[1]
}

$updatedCargo = $cargoText -replace '(?m)^version\s*=\s*"\d+\.\d+\.\d+"', "version = `"$newVer`""
Set-Content -Path $cargoPath -Value $updatedCargo -NoNewline

Write-Host "Menjalankan cargo test untuk update Cargo.lock & verifikasi..." -ForegroundColor Cyan
cargo test
if ($LASTEXITCODE -ne 0) {
    Write-Error "cargo test gagal, rilis dibatalkan."
}

& "$PSScriptRoot\auto-upload.ps1" -Message "Release $Tag" -ReleaseTag $Tag
