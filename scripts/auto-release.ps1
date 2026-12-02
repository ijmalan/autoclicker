param(
    [Parameter(Mandatory = $true)]
    [string]$Tag
)

$ErrorActionPreference = "Stop"
if ($Tag -notmatch "^v\d+\.\d+\.\d+") {
    Write-Error "Format tag harus seperti v1.0.0 atau v1.0.1"
}

& "$PSScriptRoot\auto-upload.ps1" -Message "Release $Tag" -ReleaseTag $Tag
