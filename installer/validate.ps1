$tempRoot = Join-Path $env:TEMP "wcmusic-inno-validation"
$installer = Join-Path $env:TEMP "innosetup-6.7.3.exe"

if (Test-Path -LiteralPath $tempRoot) {
    Remove-Item -LiteralPath $tempRoot -Recurse -Force
}
New-Item -ItemType Directory -Force -Path $tempRoot | Out-Null

if (-not (Test-Path -LiteralPath $installer)) {
    Invoke-WebRequest `
        -Uri "https://github.com/jrsoftware/issrc/releases/download/is-6_7_3/innosetup-6.7.3.exe" `
        -OutFile $installer
}

$installerHash = (Get-FileHash -LiteralPath $installer -Algorithm SHA256).Hash
if ($installerHash -ne "9C73C3BAE7ED48D44112A0F48E66742C00090BDB5BEF71D9D3C056C66E97B732") {
    throw "Inno Setup installer checksum did not match the pinned release."
}

$installProcess = Start-Process -FilePath $installer -ArgumentList @(
    "/VERYSILENT",
    "/SUPPRESSMSGBOXES",
    "/NORESTART",
    "/DIR=$tempRoot"
) -Wait -NoNewWindow -PassThru
if ($installProcess.ExitCode -ne 0) {
    throw "Inno Setup installation failed with exit code $($installProcess.ExitCode)."
}

$iscc = Join-Path $tempRoot "ISCC.exe"
if (-not (Test-Path -LiteralPath $iscc)) {
    throw "ISCC not found at $iscc"
}

$scriptPath = Join-Path (Get-Location) "installer\wcmusic.iss"
& $iscc "/DMyAppVersion=1.2.129" $scriptPath
if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
}

Get-Item "dist\wcmusic-windows-x64-setup.exe" | Select-Object FullName, Length
