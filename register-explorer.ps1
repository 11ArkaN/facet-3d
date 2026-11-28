param(
    [switch]$Unregister
)

$ErrorActionPreference = "Stop"
$exe = Join-Path $PSScriptRoot "target\release\facet.exe"
if (-not (Test-Path $exe)) {
    $localExe = Join-Path $PSScriptRoot "facet.exe"
    if (Test-Path $localExe) {
        $exe = $localExe
    } else {
        Write-Error "facet.exe not found. Build first with: cargo build --release"
        exit 1
    }
}

if ($Unregister) {
    & $exe --unregister
    Write-Host "Removed .glb and .gltf associations from Windows Explorer." -ForegroundColor Yellow
} else {
    & $exe --register
    Write-Host "Registered Facet 3D Viewer for .glb and .gltf in Windows Explorer:" -ForegroundColor Green
    Write-Host "  $exe"
}
