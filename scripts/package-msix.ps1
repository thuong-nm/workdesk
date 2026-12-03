<#
.SYNOPSIS
  Packages target\release\workdesk.exe as the Microsoft Store MSIX (DECISIONS D84). Windows only.

.DESCRIPTION
  Builds target\msix\layout (workdesk.exe, packaging\msix\Assets, and packaging\msix\AppxManifest.xml with its
  version filled in), indexes the images into resources.pri (makepri) and packs
  target\msix\Workdesk_<version>_x64.msix (makeappx). That package is unsigned, which is what Partner Center
  takes: the Store signs it.

  -TestCopy also writes Workdesk_<version>_x64.test.msix, signed with a new self-signed certificate whose subject
  is the manifest's Publisher, and workdesk-test.cer. To install the test copy, import the .cer into
  Cert:\LocalMachine\TrustedPeople (as administrator), then open the .msix. Never upload the test copy.

  Build the executable first, from app\:  pnpm tauri build --no-bundle

.PARAMETER Version
  The four-part package version. Default: the Cargo.toml [workspace.package] version followed by ".0".
#>
param(
  [string]$Version,
  [switch]$TestCopy
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root 'target\msix'
$layout = Join-Path $out 'layout'
$exe = Join-Path $root 'target\release\workdesk.exe'
$manifestPath = Join-Path $root 'packaging\msix\AppxManifest.xml'

function Invoke-Tool([string]$Tool, [string[]]$Arguments) {
  & $Tool @Arguments
  if ($LASTEXITCODE -ne 0) { throw "$(Split-Path -Leaf $Tool) failed with exit code $LASTEXITCODE." }
}

if (-not $Version) {
  $cargo = Get-Content (Join-Path $root 'Cargo.toml') -Raw
  $m = [regex]::Match($cargo, '(?ms)^\[workspace\.package\][^\[]*?^version\s*=\s*"([^"]+)"')
  if (-not $m.Success) { throw 'Cargo.toml has no [workspace.package] version.' }
  $Version = "$($m.Groups[1].Value).0"
}
# Four parts, the first not 0 and the fourth 0 (reserved for the Store), each at most 65535 (DECISIONS D87).
if ($Version -notmatch '^[1-9]\d*\.\d+\.\d+\.0$' -or ($Version.Split('.') | Where-Object { [int64]$_ -gt 65535 })) {
  throw "Package version '$Version' must be x.y.z.0 with x >= 1 and every part <= 65535. Pre-releases can't go to the Store."
}

$manifest = Get-Content $manifestPath -Raw
if ($manifest.Contains('REPLACE_WITH_')) {
  throw "$manifestPath still has REPLACE_WITH_ placeholders: copy Name, Publisher and PublisherDisplayName from Partner Center > Product management > Product identity."
}
if (-not (Test-Path $exe)) { throw "$exe not found. Build it first, from app\: pnpm tauri build --no-bundle" }

# The newest Windows SDK that has makeappx.
$kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
$bin = Get-ChildItem $kits -Directory -Filter '10.*' -ErrorAction SilentlyContinue |
  Sort-Object { [version]$_.Name } -Descending |
  ForEach-Object { Join-Path $_.FullName 'x64' } |
  Where-Object { Test-Path (Join-Path $_ 'makeappx.exe') } |
  Select-Object -First 1
if (-not $bin) { throw "No Windows SDK with makeappx.exe under $kits. Install the Windows SDK." }

Remove-Item $out -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force (Join-Path $layout 'Assets') | Out-Null
Copy-Item $exe $layout
Copy-Item (Join-Path $root 'packaging\msix\Assets\*.png') (Join-Path $layout 'Assets')
[IO.File]::WriteAllText((Join-Path $layout 'AppxManifest.xml'), $manifest.Replace('@VERSION@', $Version), [Text.UTF8Encoding]::new($false))

# resources.pri lets Windows pick the right scale / target size of each image named in the manifest.
$priConfig = Join-Path $out 'priconfig.xml'
Invoke-Tool (Join-Path $bin 'makepri.exe') @('createconfig', '/cf', $priConfig, '/dq', 'en-US', '/pv', '10.0.0', '/o')
Invoke-Tool (Join-Path $bin 'makepri.exe') @('new', '/pr', $layout, '/cf', $priConfig, '/mn', (Join-Path $layout 'AppxManifest.xml'), '/of', (Join-Path $layout 'resources.pri'), '/o')

$msix = Join-Path $out "Workdesk_${Version}_x64.msix"
Invoke-Tool (Join-Path $bin 'makeappx.exe') @('pack', '/d', $layout, '/p', $msix, '/h', 'SHA256', '/o')
Write-Host "Store package (unsigned, for Partner Center): $msix"

if ($TestCopy) {
  $publisher = ([xml]$manifest).Package.Identity.Publisher
  $cert = New-SelfSignedCertificate -Type Custom -Subject $publisher -KeyUsage DigitalSignature `
    -FriendlyName 'Workdesk MSIX test' -CertStoreLocation 'Cert:\CurrentUser\My' `
    -TextExtension @('2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}')
  try {
    $test = Join-Path $out "Workdesk_${Version}_x64.test.msix"
    Copy-Item $msix $test
    Invoke-Tool (Join-Path $bin 'signtool.exe') @('sign', '/fd', 'SHA256', '/sha1', $cert.Thumbprint, '/s', 'My', $test)
    Export-Certificate -Cert $cert -FilePath (Join-Path $out 'workdesk-test.cer') | Out-Null
    Write-Host "Test copy (self-signed, for installing before you submit): $test"
  } finally {
    # The private key is not kept: a new test certificate is made each time.
    Remove-Item -Path "Cert:\CurrentUser\My\$($cert.Thumbprint)"
  }
}
