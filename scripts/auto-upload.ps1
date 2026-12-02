param(
    [string]$Message = "",
    [string]$RepoUrl = "",
    [string]$ReleaseTag = ""
)

$ErrorActionPreference = "Stop"
Set-Location (Split-Path -Parent $PSScriptRoot)

if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
    Write-Error "Git belum terinstall. Install Git for Windows terlebih dahulu."
}

if (-not (Test-Path ".git")) {
    Write-Host "[1/4] Inisialisasi Git repository..." -ForegroundColor Cyan
    git init -b main | Out-Null
} else {
    $branch = git branch --show-current
    if ([string]::IsNullOrWhiteSpace($branch)) {
        git checkout -b main | Out-Null
    }
}

$remote = git remote 2>$null | Where-Object { $_ -eq "origin" }
if (-not $remote) {
    if ([string]::IsNullOrWhiteSpace($RepoUrl)) {
        $RepoUrl = Read-Host "Masukkan URL Repository GitHub (contoh: https://github.com/username/mnxmn-autoclicker.git)"
    }
    if ([string]::IsNullOrWhiteSpace($RepoUrl)) {
        Write-Error "URL Repository GitHub wajib diisi untuk pertama kali."
    }
    git remote add origin $RepoUrl
    Write-Host "Remote 'origin' diset ke $RepoUrl" -ForegroundColor Green
}

Write-Host "[2/4] Menambahkan file project..." -ForegroundColor Cyan
git add -A

$status = git status --porcelain
if (-not [string]::IsNullOrWhiteSpace($status)) {
    if ([string]::IsNullOrWhiteSpace($Message)) {
        $ts = Get-Date -Format "yyyy-MM-dd HH:mm"
        $Message = "Update MNXMN Auto Clicker ($ts)"
    }
    Write-Host "[3/4] Commit perubahan: $Message" -ForegroundColor Cyan
    git commit -m "$Message"
} else {
    Write-Host "[3/4] Tidak ada perubahan baru untuk di-commit." -ForegroundColor Yellow
}

$currentBranch = git branch --show-current
Write-Host "[4/4] Mengupload ke GitHub ($currentBranch)..." -ForegroundColor Cyan
git push -u origin $currentBranch

if (-not [string]::IsNullOrWhiteSpace($ReleaseTag)) {
    Write-Host "Membuat & mengupload tag rilis $ReleaseTag (memicu Auto Build GitHub)..." -ForegroundColor Magenta
    git tag -f $ReleaseTag
    git push -f origin $ReleaseTag
}

Write-Host "Selesai! Project berhasil diupload ke GitHub." -ForegroundColor Green
