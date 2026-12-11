# Packages the built pixelslim.exe into an unsigned .msix for Microsoft Store upload.
# The Store signs the package for you, so no certificate is needed for submission.
# Identity values come from Partner Center > Product identity.
$ErrorActionPreference = "Stop"

$root = Resolve-Path "$PSScriptRoot/.."
$exe = Join-Path $root "src-tauri/target/release/pixelslim.exe"
if (-not (Test-Path $exe)) { throw "Build the app first: $exe not found" }

$name = if ($env:MSIX_IDENTITY_NAME) { $env:MSIX_IDENTITY_NAME } else { "TNPixel.PixelSlimImageCompressor" }
$publisher = if ($env:MSIX_PUBLISHER) { $env:MSIX_PUBLISHER } else { "CN=EE07F8A5-AD1B-49C7-A5E9-8D513F1DF980" }
$pubName = if ($env:MSIX_PUBLISHER_DISPLAY_NAME) { $env:MSIX_PUBLISHER_DISPLAY_NAME } else { "TNPixel" }

# Store versions are Major.Minor.Build.Revision and the last part must be 0.
$tauriVersion = (Get-Content (Join-Path $root "src-tauri/tauri.conf.json") | ConvertFrom-Json).version
$version = "$tauriVersion.0"

$stage = Join-Path $root "store/stage"
$out = Join-Path $root "store/out"
Remove-Item $stage, $out -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Path "$stage/Assets", $out | Out-Null

Copy-Item $exe $stage
$icons = Join-Path $root "src-tauri/icons"
Copy-Item "$icons/StoreLogo.png" "$stage/Assets/StoreLogo.png"
Copy-Item "$icons/Square150x150Logo.png" "$stage/Assets/Square150x150Logo.png"
Copy-Item "$icons/Square44x44Logo.png" "$stage/Assets/Square44x44Logo.png"

(Get-Content "$PSScriptRoot/AppxManifest.template.xml" -Raw) `
  -replace "{{IDENTITY_NAME}}", $name `
  -replace "{{PUBLISHER}}", $publisher `
  -replace "{{PUBLISHER_DISPLAY_NAME}}", $pubName `
  -replace "{{VERSION}}", $version |
  Set-Content "$stage/AppxManifest.xml" -Encoding utf8

$makeappx = Get-ChildItem "${env:ProgramFiles(x86)}/Windows Kits/10/bin/*/x64/makeappx.exe" |
  Sort-Object FullName -Descending | Select-Object -First 1
if (-not $makeappx) { throw "makeappx.exe not found (install the Windows SDK)" }

& $makeappx.FullName pack /d $stage /p "$out/PixelSlim_$version.msix" /o
if ($LASTEXITCODE -ne 0) { throw "makeappx failed" }
Write-Host "Created $out/PixelSlim_$version.msix"
