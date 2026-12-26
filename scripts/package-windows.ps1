# P30+ / P59: Windows packages - zip (portable, guaranteed) + MSI (WiX full install, guaranteed).
#
# MSI covers the formal distribution essentials:
#   - WixUI_InstallDir wizard (License page + install dir + finish)
#   - Start Menu shortcut (ProgramMenuFolder, auto-removed on uninstall)
#   - Control Panel uninstall entry (ARP: Manufacturer/HelpLink/icon)
#   - perMachine install + MajorUpgrade (auto-upgrade older versions)
#   - exe icon embedded at build time (build.rs winresource); shortcut reuses duetdiff.ico
#
# NOTE: keep this file ASCII-only. Windows PowerShell 5.1 reads BOM-less files as
# ANSI, so non-ASCII text breaks parsing on CI.
#
# Usage:
#   powershell -File scripts/package-windows.ps1 [-Bin target\release\duetdiff.exe] [-OutDir dist] [-WixDir <wix311-dir>]
#
# Outputs: dist\DuetDiff-<ver>-windows-x86_64.zip
#          dist\DuetDiff-<ver>-windows-x86_64.msi
param(
  [string]$Bin = "target\release\duetdiff.exe",
  [string]$OutDir = "dist",
  [string]$WixDir = ""   # optional: dir containing candle.exe/light.exe; else PATH
)

$ErrorActionPreference = "Stop"

# Version: read from Cargo.toml
$Cargo = Get-Content "Cargo.toml" -Raw
$Ver = [regex]::Match($Cargo, '^version\s*=\s*"([^"]+)"', [System.Text.RegularExpressions.RegexOptions]::Multiline).Groups[1].Value
if (-not $Ver) { $Ver = "0.1.0" }

if (-not (Test-Path $Bin)) {
  Write-Error "Binary not found: $Bin (run cargo build --release first)"
  exit 1
}

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
# Resolve to absolute path: later steps run inside Push-Location (temp work dir),
# so a relative OutDir would resolve against the temp dir and break Copy-Item.
$OutDir = (Get-Item $OutDir).FullName
$Base = "DuetDiff-$Ver-windows-x86_64"

# Icon is required for the formal package; fail loudly if missing.
if (-not (Test-Path "assets\duetdiff\duetdiff.ico")) {
  Write-Error "assets\duetdiff\duetdiff.ico not found"
  exit 1
}

# ---------------------------------------------------------------- 1) zip (portable)
$Zip = Join-Path $OutDir "$Base.zip"
$Stage = Join-Path $env:TEMP "bcr-stage-$([guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory -Force -Path $Stage | Out-Null
Copy-Item $Bin (Join-Path $Stage "duetdiff.exe")
Copy-Item $Bin (Join-Path $Stage "bcr.exe")
Copy-Item "assets\duetdiff\duetdiff.ico" (Join-Path $Stage "duetdiff.ico")
@"
DuetDiff $Ver - File comparison, merge and folder sync
Portable edition: unzip and double-click duetdiff.exe, no install needed.
For the full installer (Start Menu shortcut / uninstall entry), use the .msi.
Usage: duetdiff --help
GUI:   duetdiff gui
"@ | Set-Content (Join-Path $Stage "README.txt") -Encoding UTF8
Compress-Archive -Path (Join-Path $Stage "*") -DestinationPath $Zip -Force
Remove-Item -Recurse -Force $Stage
Write-Host "OK $Zip"

# ---------------------------------------------------------------- 2) MSI (WiX)
# Locate toolchain: prefer $WixDir, else PATH
function Find-WixTool([string]$Name) {
  if ($WixDir -and (Test-Path (Join-Path $WixDir "$Name.exe"))) {
    return Join-Path $WixDir "$Name.exe"
  }
  $cmd = Get-Command $Name -ErrorAction SilentlyContinue
  if ($cmd) { return $cmd.Source }
  return $null
}

$candle = Find-WixTool "candle"
$light  = Find-WixTool "light"
if (-not $candle -or -not $light) {
  Write-Error "WiX toolchain (candle/light) not found. Pass -WixDir <wix311-dir> or add to PATH."
  exit 1
}

$WixWork = Join-Path $env:TEMP "bcr-wix-$([guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory -Force -Path $WixWork | Out-Null
Copy-Item $Bin (Join-Path $WixWork "duetdiff.exe")
Copy-Item "assets\duetdiff\duetdiff.ico" (Join-Path $WixWork "duetdiff.ico")

# License.rtf: build a minimal RTF from LICENSE (WiX License page requires .rtf)
$LicenseText = (Get-Content "LICENSE" -Raw).Trim()
$Escaped = $LicenseText -replace '\\', '\\' -replace '\{', '\{' -replace '\}', '\}'
$Rtf = "{\rtf1\ansi\deff0 {\fonttbl {\f0 \fnil Consolas;}}\f0\fs20 " +
       ($Escaped -replace "`r?`n", "\par ") + "\par }"
Set-Content -Path (Join-Path $WixWork "License.rtf") -Value $Rtf -Encoding ASCII

$Wxs = Join-Path $WixWork "bcr.wxs"
# Single-quoted here-string so PowerShell does NOT interpolate `$(var.Version)`
# (that is a WiX preprocessor variable); replace the placeholder with the real version.
$WxsTemplate = @'
<?xml version="1.0" encoding="UTF-8"?>
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
  <Product Id="*" Name="DuetDiff" Language="1033" Version="$(var.Version)"
           Manufacturer="DuetDiff" UpgradeCode="{B4C2E7A1-3D6F-4A9B-8C1D-2E5F6A7B8C9D}">
    <Package InstallerVersion="200" Compressed="yes" InstallScope="perMachine"
             Platform="x64"
             Manufacturer="DuetDiff" Description="DuetDiff file comparison, merge and folder sync"
             Keywords="diff,compare,merge,sync" />

    <!-- Auto-upgrade older versions; allow same-version reinstall -->
    <MajorUpgrade DowngradeErrorMessage="A newer version of DuetDiff is already installed."
                  AllowSameVersionUpgrades="yes" />

    <MediaTemplate EmbedCab="yes" />

    <!-- Icons: shortcut + Control Panel uninstall entry -->
    <Icon Id="app.ico" SourceFile="duetdiff.ico" />
    <Property Id="ARPPRODUCTICON" Value="app.ico" />
    <Property Id="ARPHELPLINK" Value="https://github.com/kevienkay/bcr" />
    <Property Id="ARPCOMMENTS" Value="DuetDiff file comparison, merge and folder sync" />

    <!-- Install wizard: License + dir selection + finish -->
    <WixVariable Id="WixUILicenseRtf" Value="License.rtf" />
    <UIRef Id="WixUI_InstallDir" />
    <Property Id="WIXUI_INSTALLDIR" Value="INSTALLDIR" />

    <Directory Id="TARGETDIR" Name="SourceDir">
      <Directory Id="ProgramFiles64Folder">
        <Directory Id="INSTALLDIR" Name="DuetDiff" />
      </Directory>
      <Directory Id="ProgramMenuFolder">
        <Directory Id="ProgramMenuDir" Name="DuetDiff">
          <Component Id="StartMenuShortcut" Guid="{7A1F0C22-4B8D-4E6A-9C35-2D8B1A6F4E03}">
            <Shortcut Id="AppShortcut" Name="DuetDiff" Description="DuetDiff file comparison tool"
                      Target="[INSTALLDIR]duetdiff.exe" WorkingDirectory="INSTALLDIR"
                      Icon="app.ico" IconIndex="0">
              <ShortcutProperty Key="System.AppUserModel.ID" Value="com.duetdiff.app" />
            </Shortcut>
            <RemoveFolder Id="ProgramMenuDir" On="uninstall" />
            <RegistryValue Root="HKCU" Key="Software\bcr" Name="installed"
                           Type="integer" Value="1" KeyPath="yes" />
          </Component>
        </Directory>
      </Directory>
    </Directory>

    <Feature Id="Main" Title="DuetDiff" Level="1">
      <Component Id="C1" Guid="*" Directory="INSTALLDIR">
        <File Id="F1" Source="duetdiff.exe" KeyPath="yes">
          <CopyFile Id="LegacyBcr" DestinationDirectory="INSTALLDIR" DestinationName="bcr.exe" />
        </File>
      </Component>
      <Component Id="ExplorerMenu" Guid="{C606D804-C0D3-4259-AC19-12B4438203DA}" Directory="INSTALLDIR" Win64="yes">
        <RegistryKey Root="HKLM" Key="Software\Classes\*\shell\bcr.Compare">
          <RegistryValue Type="string" Value="Open in DuetDiff" KeyPath="yes" />
          <RegistryValue Name="MultiSelectModel" Type="string" Value="Single" />
          <RegistryValue Key="command" Type="string" Value="&quot;[#F1]&quot; gui --open &quot;%1&quot;" />
        </RegistryKey>
        <RegistryKey Root="HKLM" Key="Software\Classes\Directory\shell\bcr.Compare">
          <RegistryValue Type="string" Value="Open in DuetDiff" />
          <RegistryValue Name="MultiSelectModel" Type="string" Value="Single" />
          <RegistryValue Key="command" Type="string" Value="&quot;[#F1]&quot; gui --open &quot;%1&quot;" />
        </RegistryKey>
      </Component>
      <Component Id="ExplorerComparePair" Guid="{C0E1AF25-964F-4908-B4B6-9B2BA975950D}" Directory="INSTALLDIR" Win64="yes">
        <RegistryKey Root="HKLM" Key="Software\Classes\*\shell\bcr.SelectLeft">
          <RegistryValue Type="string" Value="Select Left in DuetDiff" KeyPath="yes" />
          <RegistryValue Name="MultiSelectModel" Type="string" Value="Single" />
          <RegistryValue Key="command" Type="string" Value="&quot;[#F1]&quot; gui --select-left &quot;%1&quot;" />
        </RegistryKey>
        <RegistryKey Root="HKLM" Key="Software\Classes\*\shell\bcr.CompareWithLeft">
          <RegistryValue Type="string" Value="Compare with Left in DuetDiff" />
          <RegistryValue Name="MultiSelectModel" Type="string" Value="Single" />
          <RegistryValue Key="command" Type="string" Value="&quot;[#F1]&quot; gui --compare-with-left &quot;%1&quot;" />
        </RegistryKey>
        <RegistryKey Root="HKLM" Key="Software\Classes\Directory\shell\bcr.SelectLeft">
          <RegistryValue Type="string" Value="Select Left in DuetDiff" />
          <RegistryValue Name="MultiSelectModel" Type="string" Value="Single" />
          <RegistryValue Key="command" Type="string" Value="&quot;[#F1]&quot; gui --select-left &quot;%1&quot;" />
        </RegistryKey>
        <RegistryKey Root="HKLM" Key="Software\Classes\Directory\shell\bcr.CompareWithLeft">
          <RegistryValue Type="string" Value="Compare with Left in DuetDiff" />
          <RegistryValue Name="MultiSelectModel" Type="string" Value="Single" />
          <RegistryValue Key="command" Type="string" Value="&quot;[#F1]&quot; gui --compare-with-left &quot;%1&quot;" />
        </RegistryKey>
      </Component>
      <ComponentRef Id="StartMenuShortcut" />
    </Feature>
  </Product>
</Wix>
'@
$WxsContent = $WxsTemplate.Replace('$(var.Version)', $Ver)
Set-Content -Path $Wxs -Value $WxsContent -Encoding UTF8

Push-Location $WixWork
try {
  & $candle -arch x64 -dVersion="$Ver" bcr.wxs | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "candle failed (exit $LASTEXITCODE)" }
  # -sval: skip ICE validation. Hosted CI runners (GitHub Actions service accounts)
  # cannot run ICE validation (needs interactive Windows Installer session), so it
  # fails with exit 204 on CI even for valid packages. FireGiant docs confirm hosted
  # CI is incompatible with validation; the only option is to suppress it.
  & $light -sval -ext WixUIExtension -o "bcr.msi" "bcr.wixobj" | Out-Null
  if ($LASTEXITCODE -ne 0) { throw "light failed (exit $LASTEXITCODE)" }
  $Msi = Join-Path $OutDir "$Base.msi"
  Copy-Item "bcr.msi" $Msi -Force
  Write-Host "OK $Msi ($([math]::Round((Get-Item $Msi).Length/1MB,1)) MB)"
} catch {
  Write-Error "MSI build failed: $($_.Exception.Message)"
  exit 1
} finally {
  Pop-Location
  Remove-Item -Recurse -Force $WixWork
}
