<#
.SYNOPSIS
    One-click Android release keystore generator & local/GitHub Actions signing setup for ArtGlean.

.DESCRIPTION
    1. Generates a PKCS12 4096-bit RSA release keystore (default: ~/.android/artglean-release.jks)
       without overwriting an existing keystore unless -Force is specified.
    2. Writes local gitignored `src-tauri/gen/android/keystore.properties` for local signed builds.
    3. Copies the Base64 keystore payload to clipboard for GitHub Actions Secret `ANDROID_KEYSTORE_BASE64`.
    4. Optionally uploads all 4 signing Secrets to GitHub via `gh secret set` if GitHub CLI is installed.
#>
[CmdletBinding()]
param(
    [string]$KeystorePath = (Join-Path $HOME '.android\artglean-release.jks'),
    [string]$KeyAlias = 'artglean',
    [string]$DName = 'CN=ArtGlean, OU=Release, O=ArtGlean, L=Unknown, ST=Unknown, C=US',
    [int]$ValidityDays = 10000,
    [switch]$Force
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Resolve-Keytool {
    if ($env:JAVA_HOME) {
        $candidate = Join-Path $env:JAVA_HOME 'bin\keytool.exe'
        if (Test-Path $candidate) { return $candidate }
    }
    $cmd = Get-Command keytool -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }

    $searchRoots = @(
        'C:\Program Files\Eclipse Adoptium',
        'C:\Program Files\Java',
        'C:\Program Files\Android\Android Studio\jbr'
    )
    foreach ($root in $searchRoots) {
        if (Test-Path $root) {
            $found = Get-ChildItem -Path $root -Recurse -Filter 'keytool.exe' -ErrorAction SilentlyContinue | Select-Object -First 1
            if ($found) { return $found.FullName }
        }
    }
    throw 'keytool.exe not found. Please set JAVA_HOME to your JDK directory and re-run.'
}

function Convert-SecureStringToPlain([Security.SecureString]$sec) {
    $bstr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($sec)
    try {
        return [Runtime.InteropServices.Marshal]::PtrToStringBSTR($bstr)
    } finally {
        [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($bstr)
    }
}

function New-RandomPassword([int]$length = 24) {
    # Safe printable charset without Java .properties special delimiters (\, #, !, =, :)
    $chars = 'abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789-_@'
    $bytes = New-Object byte[] $length
    $rng = [Security.Cryptography.RandomNumberGenerator]::Create()
    try {
        $rng.GetBytes($bytes)
    } finally {
        $rng.Dispose()
    }
    $sb = New-Object Text.StringBuilder $length
    for ($i = 0; $i -lt $length; $i++) {
        [void]$sb.Append($chars[$bytes[$i] % $chars.Length])
    }
    return $sb.ToString()
}

function Escape-JavaPropertiesValue([string]$val) {
    return $val.Replace('\', '\\').Replace(':', '\:').Replace('=', '\=')
}

$repoRoot = Split-Path -Parent $PSScriptRoot
$propsPath = Join-Path $repoRoot 'src-tauri\gen\android\keystore.properties'
$keytool = Resolve-Keytool

Write-Host ''
Write-Host '=== ArtGlean Android Release Signing Setup ===' -ForegroundColor Cyan
Write-Host "Keytool  : $keytool"
Write-Host "Keystore : $KeystorePath"
Write-Host "Alias    : $KeyAlias"
Write-Host ''

$keystoreExists = Test-Path $KeystorePath
$generatedPassword = $false
$password = ''

if ($keystoreExists -and -not $Force) {
    Write-Host 'Existing keystore detected; reusing it (pass -Force to overwrite).' -ForegroundColor Yellow
    $sec = Read-Host 'Enter existing keystore password' -AsSecureString
    $password = Convert-SecureStringToPlain $sec
    if ([string]::IsNullOrWhiteSpace($password)) {
        throw 'Password cannot be empty.'
    }
} else {
    if ($keystoreExists -and $Force) {
        Remove-Item -Force $KeystorePath
    }

    $ksDir = Split-Path -Parent $KeystorePath
    if ($ksDir -and -not (Test-Path $ksDir)) {
        New-Item -ItemType Directory -Force -Path $ksDir | Out-Null
    }

    Write-Host 'Enter a keystore password (min 6 chars), or press Enter to auto-generate a strong password:'
    $sec1 = Read-Host 'Password' -AsSecureString
    $password = Convert-SecureStringToPlain $sec1

    if ([string]::IsNullOrEmpty($password)) {
        $password = New-RandomPassword 24
        $generatedPassword = $true
    } else {
        if ($password.Length -lt 6) {
            throw 'Keystore password must be at least 6 characters.'
        }
        $sec2 = Read-Host 'Confirm password' -AsSecureString
        $confirm = Convert-SecureStringToPlain $sec2
        if ($password -cne $confirm) {
            throw 'Passwords do not match.'
        }
    }

    Write-Host 'Generating 4096-bit PKCS12 release keystore...' -ForegroundColor Cyan
    & $keytool -genkeypair `
        -keystore $KeystorePath `
        -storetype PKCS12 `
        -keyalg RSA `
        -keysize 4096 `
        -validity $ValidityDays `
        -alias $KeyAlias `
        -dname $DName `
        -storepass $password `
        -keypass $password
    if ($LASTEXITCODE -ne 0) {
        throw "keytool failed with exit code $LASTEXITCODE"
    }
    Write-Host 'Keystore created successfully.' -ForegroundColor Green
}

# 1. Write local gitignored keystore.properties
$normalizedStorePath = ($KeystorePath -replace '\\', '/')
$propsLines = @(
    '# Local Android release signing config (gitignored; never commit)'
    "storeFile=$normalizedStorePath"
    "storePassword=$(Escape-JavaPropertiesValue $password)"
    "keyAlias=$(Escape-JavaPropertiesValue $KeyAlias)"
    "keyPassword=$(Escape-JavaPropertiesValue $password)"
)
[IO.File]::WriteAllLines($propsPath, $propsLines, [Text.UTF8Encoding]::new($false))
Write-Host "Wrote local signing config: $propsPath" -ForegroundColor Green

# 2. Export Base64 to clipboard
$base64 = [Convert]::ToBase64String([IO.File]::ReadAllBytes($KeystorePath))
try {
    Set-Clipboard -Value $base64
    Write-Host 'Copied ANDROID_KEYSTORE_BASE64 to clipboard.' -ForegroundColor Green
} catch {
    Write-Warning 'Could not copy to clipboard automatically.'
}

# 3. Optional: upload secrets directly via GitHub CLI
$gh = Get-Command gh -ErrorAction SilentlyContinue
if ($gh) {
    Write-Host ''
    $pushGh = Read-Host 'GitHub CLI (gh) detected. Upload all 4 signing secrets to this repo now? (y/N)'
    if ($pushGh -match '^[Yy]$') {
        $base64 | & $gh.Source secret set ANDROID_KEYSTORE_BASE64
        $password | & $gh.Source secret set ANDROID_KEYSTORE_PASSWORD
        $KeyAlias | & $gh.Source secret set ANDROID_KEY_ALIAS
        $password | & $gh.Source secret set ANDROID_KEY_PASSWORD
        if ($LASTEXITCODE -eq 0) {
            Write-Host 'Uploaded all 4 GitHub Actions secrets successfully.' -ForegroundColor Green
        } else {
            Write-Warning 'gh secret set returned a non-zero exit code. Check `gh auth status` and repo remote.'
        }
    }
}

Write-Host ''
Write-Host '=== Summary (back up your .jks file and password safely!) ===' -ForegroundColor Cyan
Write-Host "Keystore file           : $KeystorePath"
Write-Host "ANDROID_KEY_ALIAS       : $KeyAlias"
if ($generatedPassword) {
    Write-Host "ANDROID_KEYSTORE_PASSWORD : $password" -ForegroundColor Yellow
    Write-Host "ANDROID_KEY_PASSWORD      : $password" -ForegroundColor Yellow
} else {
    Write-Host 'ANDROID_KEYSTORE_PASSWORD : (the password you entered)'
    Write-Host 'ANDROID_KEY_PASSWORD      : (same as store password)'
}
Write-Host 'ANDROID_KEYSTORE_BASE64 : copied to clipboard'
Write-Host ''
Write-Host 'Local Android release builds will now automatically sign with this keystore.' -ForegroundColor Green
