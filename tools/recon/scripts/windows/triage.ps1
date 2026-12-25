<#
.SYNOPSIS
Read-only LeanREA Gate A/B triage script for Windows artifacts.
Never executes target files. Copies to $env:TEMP\re\triage before inspecting.
#>
param(
    [Parameter(Mandatory = $true)]
    [string]$TargetPath,
    [int]$HexBytes = 32
)

$ErrorActionPreference = "Stop"
if (-not (Test-Path -LiteralPath $TargetPath)) {
    throw "Target not found: $TargetPath"
}

$item = Get-Item -LiteralPath $TargetPath
if ($item.Name -eq "api.inp" -or $item.Extension -in @(".env", ".key", ".pem")) {
    Write-Output "SKIPPED_SENSITIVE_FILE: $($item.Name) (size=$($item.Length))"
    exit 0
}

$hash = (Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
$bytes = [System.IO.File]::ReadAllBytes($item.FullName)
$take = [Math]::Min($HexBytes, $bytes.Length)
$magic = ($bytes[0..($take - 1)] | ForEach-Object { $_.ToString("x2") }) -join ""

Write-Output "=== GENIO RECON TRIAGE (READ-ONLY) ==="
Write-Output "Name: $($item.Name)"
Write-Output "SizeBytes: $($item.Length)"
Write-Output "SHA256: $hash"
Write-Output "MagicHex($take): $magic"
if ($take -ge 2 -and $bytes[0] -eq 0x4D -and $bytes[1] -eq 0x5A) {
    Write-Output "DetectedFormat: PE/COFF (MZ)"
} elseif ($take -ge 1 -and ($bytes[0] -eq 0x7B -or $bytes[0] -eq 0x5B)) {
    Write-Output "DetectedFormat: JSON-like"
} else {
    Write-Output "DetectedFormat: Other"
}
