param(
    [string]$SdkRoot = $(if ($env:ANDROID_SDK_ROOT) { $env:ANDROID_SDK_ROOT } else { "D:\AndroidSdk" }),
    [string]$NdkRoot = $(if ($env:ANDROID_NDK_ROOT) { $env:ANDROID_NDK_ROOT } else { "D:\AndroidSdk\ndk\30.0.16248370" }),
    [string]$TargetDir = $(if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { "D:\Saku-target" }),
    [string]$KeystorePath = $env:CARGO_APK_RELEASE_KEYSTORE,
    [string]$KeystorePassword = $env:CARGO_APK_RELEASE_KEYSTORE_PASSWORD,
    [switch]$DebugBuild
)

$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

$env:ANDROID_HOME = $SdkRoot
$env:ANDROID_SDK_ROOT = $SdkRoot
$env:ANDROID_NDK_ROOT = $NdkRoot
$env:CARGO_TARGET_DIR = $TargetDir

$tmpDir = Join-Path $TargetDir "tmp"
New-Item -ItemType Directory -Force -Path $tmpDir | Out-Null
$env:TEMP = $tmpDir
$env:TMP = $tmpDir

if (-not $env:JAVA_HOME) {
    $jdk = Get-ChildItem "C:\Program Files\Eclipse Adoptium\jdk-*" -ErrorAction SilentlyContinue |
        Sort-Object Name -Descending |
        Select-Object -First 1 -ExpandProperty FullName
    if ($jdk) { $env:JAVA_HOME = $jdk }
}

if (-not $env:JDK_JAVAC_OPTIONS) {
    # Ensure D8 (build-tools 35.0.1) receives compatible Java 11 class files even under JDK 25+
    $env:JDK_JAVAC_OPTIONS = "-source 11 -target 11"
}

New-Item -ItemType Directory -Force -Path (Join-Path $PSScriptRoot "dist") | Out-Null
$versionLine = Get-Content (Join-Path $PSScriptRoot "Cargo.toml") |
    Where-Object { $_ -match '^version\s*=\s*"([^\"]+)"' } |
    Select-Object -First 1
if (-not $versionLine -or $versionLine -notmatch '^version\s*=\s*"([^\"]+)"') {
    throw "Tidak dapat membaca versi aplikasi dari Cargo.toml."
}
$appVersion = $Matches[1]

if ($DebugBuild) {
    Write-Host "Building debug APK..."
    $staleDebugApk = Join-Path $TargetDir "debug\apk"
    if (Test-Path $staleDebugApk) { Remove-Item -Recurse -Force $staleDebugApk }
    cargo apk2 build --lib --target-dir $TargetDir
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    $srcApk = Join-Path $TargetDir "debug\apk\saku.apk"
    $outApk = Join-Path $PSScriptRoot "dist\Saku-v$appVersion-debug.apk"
    Copy-Item -Force $srcApk $outApk
    Write-Host "Debug APK written to: $outApk"
    exit 0
}

if (-not $KeystorePath) {
    $KeystorePath = Join-Path $TargetDir "saku-release.keystore"
}

if (-not (Test-Path $KeystorePath)) {
    if (-not $KeystorePassword) {
        $sec = Read-Host "Masukkan password baru untuk release keystore ($KeystorePath)" -AsSecureString
        $KeystorePassword = [Runtime.InteropServices.Marshal]::PtrToStringAuto(
            [Runtime.InteropServices.Marshal]::SecureStringToBSTR($sec)
        )
    }
    & "$env:JAVA_HOME\bin\keytool.exe" -genkeypair -v `
        -keystore $KeystorePath -storetype PKCS12 -alias saku `
        -keyalg RSA -keysize 2048 -validity 10000 `
        -storepass $KeystorePassword -keypass $KeystorePassword `
        -dname "CN=Saku App, OU=Mobile, O=Saku, L=Jakarta, ST=Jakarta, C=ID"
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

if (-not $KeystorePassword) {
    $sec = Read-Host "Masukkan password release keystore ($KeystorePath)" -AsSecureString
    $KeystorePassword = [Runtime.InteropServices.Marshal]::PtrToStringAuto(
        [Runtime.InteropServices.Marshal]::SecureStringToBSTR($sec)
    )
}

$env:CARGO_APK_RELEASE_KEYSTORE = $KeystorePath
$env:CARGO_APK_RELEASE_KEYSTORE_PASSWORD = $KeystorePassword

$staleReleaseApk = Join-Path $TargetDir "release\apk"
if (Test-Path $staleReleaseApk) { Remove-Item -Recurse -Force $staleReleaseApk }

Write-Host "Building release APK..."
cargo apk2 build --release --lib --target-dir $TargetDir
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$soPath = Join-Path $TargetDir "aarch64-linux-android\release\libsaku.so"
$llvmNm = Join-Path $NdkRoot "toolchains\llvm\prebuilt\windows-x86_64\bin\llvm-nm.exe"
if ((Test-Path $soPath) -and (Test-Path $llvmNm)) {
    $badSyms = & $llvmNm -D -u $soPath | Select-String "_ZNSt6__ndk1"
    if ($badSyms) {
        Write-Error "Unresolved C++ NDK symbols found in libsaku.so:`n$badSyms"
        exit 1
    }
}

$srcApk = Join-Path $TargetDir "release\apk\saku.apk"
$outApk = Join-Path $PSScriptRoot "dist\Saku-v$appVersion-android.apk"
Copy-Item -Force $srcApk $outApk

$apksigner = Join-Path $SdkRoot "build-tools\35.0.1\apksigner.bat"
if (Test-Path $apksigner) {
    & $apksigner verify --verbose --print-certs $outApk
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

Write-Host "Signed release APK ready at: $outApk"
