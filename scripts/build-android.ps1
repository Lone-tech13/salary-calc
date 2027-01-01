[CmdletBinding()]
param(
    [switch]$Clean,
    [switch]$Install,
    [string]$Serial,
    [string]$KeystorePath = $env:SALARYCOLLECTOR_KEYSTORE,
    [string]$KeyAlias = $env:SALARYCOLLECTOR_KEY_ALIAS
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$ProjectRoot = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$ExpectedPackage = 'io.github.lonetech13.salarycollector'
$ExpectedAppName = 'Salary/collector'
 $ExpectedVersionCode = '8'
 $ExpectedVersionName = '1.6.0'
$ExpectedSignerSha256 = 'edbd67637e29fd7f2472b1a9da30af63d56088cf6fb634b0948c00c0f58efaa6'
$Target = 'aarch64-linux-android'
$Stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$RequiredConfigChanges = 'orientation|screenSize|smallestScreenSize|screenLayout|density|keyboard|keyboardHidden|navigation|uiMode|fontScale|locale|layoutDirection'
$ExpectedConfigMask = [Convert]::ToUInt64('40003FF4', 16)

function Find-ExistingPath {
    param([string[]]$Candidates)
    foreach ($candidate in $Candidates) {
        if ($candidate -and (Test-Path -LiteralPath $candidate)) {
            return (Resolve-Path -LiteralPath $candidate).Path
        }
    }
    return $null
}

function Invoke-Capture {
    param(
        [Parameter(Mandatory = $true)][string]$FilePath,
        [Parameter(Mandatory = $true)][string[]]$ArgumentList
    )
    $previousPreference = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $output = (& $FilePath @ArgumentList 2>&1 | Out-String)
        $exitCode = $LASTEXITCODE
    }
    finally {
        $ErrorActionPreference = $previousPreference
    }
    return [pscustomobject]@{
        ExitCode = $exitCode
        Output   = $output.Trim()
    }
}

function Invoke-Logged {
    param(
        [Parameter(Mandatory = $true)][string]$FilePath,
        [Parameter(Mandatory = $true)][string[]]$ArgumentList,
        [Parameter(Mandatory = $true)][string]$LogPath,
        [Parameter(Mandatory = $true)][string]$Step
    )
    $result = Invoke-Capture -FilePath $FilePath -ArgumentList $ArgumentList
    Set-Content -LiteralPath $LogPath -Value $result.Output -Encoding UTF8
    if ($result.ExitCode -ne 0) {
        $tail = ($result.Output -split "`r?`n" | Select-Object -Last 30) -join [Environment]::NewLine
        throw "$Step failed (exit $($result.ExitCode)). Log: $LogPath`n$tail"
    }
    return $result.Output
}

function Invoke-DxLogged {
    param(
        [Parameter(Mandatory = $true)][string]$FilePath,
        [Parameter(Mandatory = $true)][string[]]$ArgumentList,
        [Parameter(Mandatory = $true)][string]$StdOutPath,
        [Parameter(Mandatory = $true)][string]$StdErrPath,
        [Parameter(Mandatory = $true)][string]$Step
    )
    # Do not capture dx through a PowerShell pipe: the Gradle daemon can
    # inherit that pipe and keep it open after dx itself has exited. Waiting on
    # the dx process directly avoids hanging on the daemon's inherited handles.
    $process = Start-Process -FilePath $FilePath -ArgumentList $ArgumentList `
        -RedirectStandardOutput $StdOutPath -RedirectStandardError $StdErrPath `
        -NoNewWindow -PassThru
    # Cache the process handle before it exits; otherwise Windows PowerShell
    # 5.1 can return an empty ExitCode after WaitForExit().
    $null = $process.Handle
    $process.WaitForExit()
    $process.Refresh()
    $exitCode = $process.ExitCode
    $process.Dispose()
    if ($exitCode -ne 0) {
        $tail = ''
        foreach ($path in @($StdErrPath, $StdOutPath)) {
            if (Test-Path -LiteralPath $path) {
                $tail += (Get-Content -LiteralPath $path -Tail 20 -ErrorAction SilentlyContinue) -join [Environment]::NewLine
            }
        }
        throw "$Step failed (exit $exitCode). Logs: $StdOutPath and $StdErrPath`n$tail"
    }
}

function Assert-JniExports {
    param(
        [Parameter(Mandatory = $true)][string]$ReadElfOutput,
        [Parameter(Mandatory = $true)][string]$ArtifactDescription
    )
    foreach ($symbol in @('Java_dev_dioxus_main_WryActivity_create', 'JNI_OnLoad')) {
        # Require a defined, exported function: an undefined import or a local
        # symbol with the same name is not callable through JNI.
        $pattern = '(?m)^\s*\d+:\s+[0-9a-fA-F]+\s+\d+\s+FUNC\s+GLOBAL\s+DEFAULT\s+\d+\s+' +
            [regex]::Escape($symbol) + '\s*$'
        if ($ReadElfOutput -notmatch $pattern) {
            throw "Native entry point $symbol is missing or not exported as FUNC GLOBAL DEFAULT in $ArtifactDescription."
        }
    }
}

function Set-AndroidManifestConfigChanges {
    param(
        [Parameter(Mandatory = $true)][string]$ManifestPath,
        [Parameter(Mandatory = $true)][string]$ConfigChanges
    )
    if (-not (Test-Path -LiteralPath $ManifestPath)) {
        throw "Generated AndroidManifest.xml was not found at $ManifestPath."
    }
    $raw = [IO.File]::ReadAllText($ManifestPath)
    $tags = [regex]::Matches(
        $raw,
        '<activity\b[^>]*android:name="dev\.dioxus\.main\.MainActivity"[^>]*>'
    )
    if ($tags.Count -ne 1) {
        throw "Expected exactly one MainActivity in $ManifestPath, found $($tags.Count). Dioxus may have changed its Android template."
    }
    $tag = $tags[0].Value
    if ($tag -notmatch 'android:configChanges="[^"]*"') {
        throw "MainActivity in $ManifestPath has no android:configChanges attribute; refusing to guess how to patch the new Dioxus template."
    }
    $newTag = [regex]::Replace(
        $tag,
        'android:configChanges="[^"]*"',
        ('android:configChanges="' + $ConfigChanges + '"')
    )
    $newRaw = $raw.Substring(0, $tags[0].Index) + $newTag + $raw.Substring($tags[0].Index + $tags[0].Length)

    try {
        $document = New-Object System.Xml.XmlDocument
        $document.LoadXml($newRaw)
    }
    catch {
        throw "AndroidManifest.xml became invalid after patching: $($_.Exception.Message)"
    }
    $androidNs = 'http://schemas.android.com/apk/res/android'
    $activity = @($document.SelectNodes('//activity') | Where-Object {
        $_.GetAttribute('name', $androidNs) -eq 'dev.dioxus.main.MainActivity'
    })
    if ($activity.Count -ne 1) {
        throw "Patched AndroidManifest.xml does not contain exactly one MainActivity."
    }
    $actual = $activity[0].GetAttribute('configChanges', $androidNs)
    if ($actual -ne $ConfigChanges) {
        throw "AndroidManifest.xml configChanges mismatch: expected '$ConfigChanges', got '$actual'."
    }
    [IO.File]::WriteAllText($ManifestPath, $newRaw, (New-Object System.Text.UTF8Encoding($false)))
}

function Set-AndroidManifestHardening {
    param(
        [Parameter(Mandatory = $true)][string]$ManifestPath
    )
    if (-not (Test-Path -LiteralPath $ManifestPath)) {
        throw "Generated AndroidManifest.xml was not found at $ManifestPath."
    }
    $androidNs = 'http://schemas.android.com/apk/res/android'
    $raw = [IO.File]::ReadAllText($ManifestPath)
    # Dioxus/Wry adds INTERNET by default. Salary/collector is fully offline:
    # no platform permissions are needed or allowed in the final manifest.
    $raw = [regex]::Replace(
        $raw,
        '(?m)^\s*<uses-permission\b[^>]*android:name="android\.permission\.[^"]+"[^>]*/>\s*\r?\n',
        ''
    )
    if ($raw -match 'android\.permission\.') {
        throw "Generated manifest still requests an Android platform permission. Review the template before hardening."
    }
    $appTags = [regex]::Matches($raw, '<application\b[^>]*>')
    if ($appTags.Count -ne 1) {
        throw "Expected exactly one application element, found $($appTags.Count)."
    }
    $tag = $appTags[0].Value
    $tag = [regex]::Replace(
        $tag,
        '\s+android:(?:allowBackup|fullBackupContent|dataExtractionRules|usesCleartextTraffic|debuggable|testOnly)="[^"]*"',
        ''
    )
    if (-not $tag.EndsWith('>')) {
        throw 'Unexpected application tag generated by Dioxus.'
    }
    $hardening = ' android:allowBackup="false" android:fullBackupContent="false"' +
        ' android:dataExtractionRules="@xml/salary_backup_rules"' +
        ' android:usesCleartextTraffic="false" android:debuggable="false" android:testOnly="false">'
    $newTag = $tag.Substring(0, $tag.Length - 1) + $hardening
    $newRaw = $raw.Substring(0, $appTags[0].Index) + $newTag + $raw.Substring($appTags[0].Index + $appTags[0].Length)
    $document = New-Object System.Xml.XmlDocument
    $document.LoadXml($newRaw)
    $application = $document.SelectSingleNode('//application')
    if (-not $application) {
        throw 'Hardened AndroidManifest.xml has no application element.'
    }
    foreach ($name in @('allowBackup', 'fullBackupContent', 'usesCleartextTraffic', 'debuggable', 'testOnly')) {
        if ($application.GetAttribute($name, $androidNs) -ne 'false') {
            throw "Manifest hardening did not keep android:$name=false."
        }
    }
    if ($application.GetAttribute('dataExtractionRules', $androidNs) -ne '@xml/salary_backup_rules') {
        throw 'Manifest hardening did not install the no-backup dataExtractionRules.'
    }
    [IO.File]::WriteAllText($ManifestPath, $newRaw, (New-Object System.Text.UTF8Encoding($false)))
}

function Set-AndroidShareProvider {
    param(
        [Parameter(Mandatory = $true)][string]$ManifestPath
    )
    if (-not (Test-Path -LiteralPath $ManifestPath)) {
        throw "Generated AndroidManifest.xml was not found at $ManifestPath."
    }
    $raw = [IO.File]::ReadAllText($ManifestPath)
    if ($raw -match 'androidx\.core\.content\.FileProvider') {
        throw 'Generated manifest already contains a FileProvider; refusing to add a duplicate.'
    }
    if ($raw -notmatch '</application>') {
        throw 'Generated manifest has no closing application element for the share provider.'
    }
    $provider = @'
        <provider
            android:name="androidx.core.content.FileProvider"
            android:authorities="${applicationId}.fileprovider"
            android:exported="false"
            android:grantUriPermissions="true">
            <meta-data
                android:name="android.support.FILE_PROVIDER_PATHS"
                android:resource="@xml/salary_share_paths" />
        </provider>
'@
    $patched = $raw.Replace('</application>', $provider + "`r`n    </application>")
    $document = New-Object System.Xml.XmlDocument
    $document.LoadXml($patched)
    $providers = @($document.GetElementsByTagName('provider'))
    if ($providers.Count -ne 1) {
        throw 'Share provider was not inserted exactly once.'
    }
    $node = $providers[0]
    $androidNs = 'http://schemas.android.com/apk/res/android'
    if ($node.GetAttribute('name', $androidNs) -ne 'androidx.core.content.FileProvider' -or
        $node.GetAttribute('authorities', $androidNs) -ne '${applicationId}.fileprovider' -or
        $node.GetAttribute('exported', $androidNs) -ne 'false' -or
        $node.GetAttribute('grantUriPermissions', $androidNs) -ne 'true') {
        throw 'Share provider attributes are not the expected non-exported FileProvider configuration.'
    }
    [IO.File]::WriteAllText($ManifestPath, $patched, (New-Object System.Text.UTF8Encoding($false)))
}

function Set-AndroidGradleVersion {
    param(
        [Parameter(Mandatory = $true)][string]$GradlePath,
        [Parameter(Mandatory = $true)][string]$ExpectedApplicationId,
        [Parameter(Mandatory = $true)][string]$VersionCode,
        [Parameter(Mandatory = $true)][string]$VersionName
    )
    if (-not (Test-Path -LiteralPath $GradlePath)) {
        throw "Generated app/build.gradle.kts was not found at $GradlePath."
    }
    $raw = [IO.File]::ReadAllText($GradlePath)
    # Dioxus 0.6.3 derives "<registrant>.<AppPascalCase>" and ignores the last
    # label of [bundle].identifier. Normalize both Gradle identity fields to
    # the release ID that Android and the Kotlin BuildConfig import expect.
    if ([regex]::Matches($raw, '(?m)^\s*namespace\s*=\s*"[^"]+"\s*$').Count -ne 1 -or
        [regex]::Matches($raw, '(?m)^\s*applicationId\s*=\s*"[^"]+"\s*$').Count -ne 1) {
        throw 'Generated Gradle file does not have exactly one namespace and applicationId.'
    }
    $raw = [regex]::Replace($raw, '(?m)^(\s*namespace\s*=\s*")[^"]+("\s*)$', ('${1}' + $ExpectedApplicationId + '${2}'))
    $raw = [regex]::Replace($raw, '(?m)^(\s*applicationId\s*=\s*")[^"]+("\s*)$', ('${1}' + $ExpectedApplicationId + '${2}'))
    if ([regex]::Matches($raw, '(?m)^\s*versionCode\s*=\s*\d+\s*$').Count -ne 1) {
        throw 'Generated Gradle file does not have exactly one versionCode.'
    }
    if ([regex]::Matches($raw, '(?m)^\s*versionName\s*=\s*"[^"]+"\s*$').Count -ne 1) {
        throw 'Generated Gradle file does not have exactly one versionName.'
    }
    $raw2 = [regex]::Replace($raw, '(?m)^(\s*versionCode\s*=\s*)\d+(\s*)$', ('${1}' + $VersionCode + '${2}'))
    $raw2 = [regex]::Replace($raw2, '(?m)^(\s*versionName\s*=\s*")[^"]+("\s*)$', ('${1}' + $VersionName + '${2}'))
    if ($raw2 -notmatch ('(?m)^\s*versionCode\s*=\s*' + [regex]::Escape($VersionCode) + '\s*$') -or
        $raw2 -notmatch ('(?m)^\s*versionName\s*=\s*"' + [regex]::Escape($VersionName) + '"\s*$')) {
        throw 'Failed to set the generated Android version.'
    }
    [IO.File]::WriteAllText($GradlePath, $raw2, (New-Object System.Text.UTF8Encoding($false)))
}

function Assert-ApkConfigChanges {
    param(
        [Parameter(Mandatory = $true)][string]$XmlTree,
        [Parameter(Mandatory = $true)][string]$ArtifactDescription
    )
    $activityIndent = -1
    $isMainActivity = $false
    foreach ($line in ($XmlTree -split "`r?`n")) {
        if ($line -match '^(\s*)E: activity\b') {
            $activityIndent = $Matches[1].Length
            $isMainActivity = $false
            continue
        }
        if ($activityIndent -ge 0 -and $line -match '^(\s*)E: ' -and $Matches[1].Length -le $activityIndent) {
            $activityIndent = -1
            $isMainActivity = $false
        }
        if ($activityIndent -ge 0 -and $line -match 'android:name\([^)]*\)="dev\.dioxus\.main\.MainActivity"') {
            $isMainActivity = $true
            continue
        }
        if ($activityIndent -ge 0 -and $isMainActivity -and $line -match 'android:configChanges\([^)]*\)=0x([0-9A-Fa-f]+)') {
            $actual = [Convert]::ToUInt64($Matches[1], 16)
            if (($actual -band $ExpectedConfigMask) -ne $ExpectedConfigMask) {
                throw ("Packaged MainActivity configChanges mask 0x{0:X8} does not include required mask 0x{1:X8} in {2}." -f $actual, $ExpectedConfigMask, $ArtifactDescription)
            }
            return
        }
    }
    throw "Could not find MainActivity configChanges in the compiled manifest of $ArtifactDescription."
}

function Install-AndroidResources {
    param(
        [Parameter(Mandatory = $true)][string]$GeneratedResDir,
        [Parameter(Mandatory = $true)][string]$SourceResDir
    )
    if (-not (Test-Path -LiteralPath $GeneratedResDir)) {
        throw "Generated Android resource directory was not found at $GeneratedResDir."
    }
    if (-not (Test-Path -LiteralPath $SourceResDir)) {
        throw "Project Android resources were not found at $SourceResDir."
    }

    # Dioxus 0.6.3 re-creates its default green launcher resources on every
    # `dx build`. Remove all of those (and any previously copied icons) before
    # installing the project-owned adaptive icon, legacy PNGs and app label.
    Get-ChildItem -LiteralPath $GeneratedResDir -Recurse -File |
        Where-Object { $_.Name -match '^ic_launcher.*\.(xml|webp|png)$' } |
        Remove-Item -Force
    Copy-Item -Path (Join-Path $SourceResDir '*') -Destination $GeneratedResDir -Recurse -Force

    foreach ($relative in @(
        'values\strings.xml',
        'drawable\ic_launcher_background.xml',
        'drawable\ic_launcher_foreground.xml',
        'mipmap-anydpi-v26\ic_launcher.xml',
        'mipmap-mdpi\ic_launcher.png',
        'mipmap-hdpi\ic_launcher.png',
        'mipmap-xhdpi\ic_launcher.png',
        'mipmap-xxhdpi\ic_launcher.png',
        'mipmap-xxxhdpi\ic_launcher.png',
        'xml\salary_backup_rules.xml'
    )) {
        $installed = Join-Path $GeneratedResDir $relative
        if (-not (Test-Path -LiteralPath $installed)) {
            throw "Project Android resource was not installed: $installed"
        }
    }
}

function Assert-ApkBranding {
    param(
        [Parameter(Mandatory = $true)][string]$Badging,
        [Parameter(Mandatory = $true)][string]$Resources,
        [Parameter(Mandatory = $true)][string]$ExpectedLabel,
        [Parameter(Mandatory = $true)][string]$ArtifactDescription
    )
    $labelLine = "application-label:'$ExpectedLabel'"
    if (-not $Badging.Contains($labelLine)) {
        throw "Expected $labelLine in the compiled metadata of $ArtifactDescription."
    }
    foreach ($entry in @(
        'drawable/ic_launcher_background',
        'drawable/ic_launcher_foreground',
        'mipmap/ic_launcher'
    )) {
        if ($Resources -notmatch ('(?m)^\s*resource\s+0x[0-9a-fA-F]+\s+' + [regex]::Escape($entry) + '\s*$')) {
            throw "Packaged resource $entry is missing from $ArtifactDescription."
        }
    }
        if ($Resources -notmatch 'res/mipmap-anydpi-v26/ic_launcher\.xml') {
            throw "Adaptive launcher icon is missing from $ArtifactDescription."
        }
        if ($Resources -notmatch 'res/xml/salary_backup_rules\.xml') {
            throw "No-backup data-extraction rules are missing from $ArtifactDescription."
        }
    foreach ($density in @('mdpi', 'hdpi', 'xhdpi', 'xxhdpi', 'xxxhdpi')) {
        if ($Resources -notmatch ("res/mipmap-$density-v4/ic_launcher\.png")) {
            throw "Legacy $density launcher icon is missing from $ArtifactDescription."
        }
    }
    if ($Resources -match 'ic_launcher\.webp') {
        throw "A default Dioxus WebP launcher icon is still packaged in $ArtifactDescription."
    }
}

function Assert-ApkOfflineAndSecurity {
    param(
        [Parameter(Mandatory = $true)][string]$XmlTree,
        [Parameter(Mandatory = $true)][string]$ArtifactDescription
    )
    if ($XmlTree -match 'android\.permission\.') {
        throw "A platform permission is still present in the compiled manifest of $ArtifactDescription."
    }
    if ($XmlTree -match 'android:name\([^)]*\)="android\.permission\.') {
        throw "An Android permission is still requested in $ArtifactDescription."
    }
    $falsePattern = '(?:false|0x0\b)'
    foreach ($attribute in @('allowBackup', 'fullBackupContent', 'usesCleartextTraffic', 'debuggable', 'testOnly')) {
        $line = [regex]::Match($XmlTree, '(?m)^.*android:' + [regex]::Escape($attribute) + '\([^)]*\)=([^\s]+).*$')
        if (-not $line.Success) {
            throw "Expected explicit android:$attribute=false in the compiled manifest of $ArtifactDescription."
        }
        if ($line.Groups[1].Value -notmatch ('^(?:' + $falsePattern + ')')) {
            throw "Unsafe android:$attribute value '$($line.Groups[1].Value)' in $ArtifactDescription."
        }
    }
    if ($XmlTree -notmatch 'android:dataExtractionRules\([^)]*\)=@0x[0-9a-fA-F]+') {
        throw "No-backup dataExtractionRules are not wired into $ArtifactDescription."
    }
    $exportedTrue = [regex]::Matches($XmlTree, '(?m)^.*android:exported\([^)]*\)=true\b.*$')
    if ($exportedTrue.Count -ne 1) {
        throw "Expected only the launcher activity to be exported, found $($exportedTrue.Count) exported components in $ArtifactDescription."
    }
    if ($XmlTree -notmatch 'android:name\([^)]*\)="dev\.dioxus\.main\.MainActivity"') {
        throw "Launcher activity is missing from $ArtifactDescription."
    }
}

function Resolve-Toolchain {
    $toolsHome = if ($env:SALARYCALC_TOOLS_HOME) { $env:SALARYCALC_TOOLS_HOME } else { 'D:\Tools' }
    $javaHome = Find-ExistingPath @(
        $env:SALARYCALC_JAVA_HOME,
        (Join-Path $toolsHome 'jdk-21\jdk-21.0.13.1+2'),
        $env:JAVA_HOME
    )
    if (-not $javaHome -or -not (Test-Path -LiteralPath (Join-Path $javaHome 'bin\java.exe'))) {
        throw 'JDK 21 was not found. Set SALARYCALC_JAVA_HOME to a Temurin 21 installation.'
    }
    $java = Join-Path $javaHome 'bin\java.exe'
    $javaVersion = (Invoke-Capture -FilePath $java -ArgumentList @('-version')).Output
    if ($javaVersion -notmatch 'version "21(\.|")') {
        throw "JDK 21 is required, but JAVA is:`n$javaVersion"
    }

    $androidHome = Find-ExistingPath @(
        $env:SALARYCALC_ANDROID_HOME,
        'D:\Android\Sdk',
        $env:ANDROID_HOME,
        $env:ANDROID_SDK_ROOT
    )
    if (-not $androidHome) {
        throw 'Android SDK was not found. Set SALARYCALC_ANDROID_HOME.'
    }
    $adb = Join-Path $androidHome 'platform-tools\adb.exe'
    if (-not (Test-Path -LiteralPath $adb)) {
        throw "adb.exe was not found under $androidHome. Install the platform-tools package."
    }

    $ndkHome = Find-ExistingPath @(
        $env:SALARYCALC_NDK_HOME,
        (Join-Path $androidHome 'ndk\26.1.10909125'),
        $env:NDK_HOME,
        $env:ANDROID_NDK_HOME
    )
    if (-not $ndkHome) {
        throw 'Android NDK r26b was not found. Set SALARYCALC_NDK_HOME.'
    }
    $ndkBin = Join-Path $ndkHome 'toolchains\llvm\prebuilt\windows-x86_64\bin'
    $clang = Find-ExistingPath @(Join-Path $ndkBin 'aarch64-linux-android24-clang.cmd')
    if (-not $clang) {
        throw "Android API 24 clang wrapper was not found under $ndkBin."
    }

    $buildTools = Find-ExistingPath @(
        $env:SALARYCALC_BUILD_TOOLS,
        (Join-Path $androidHome 'build-tools\35.0.0')
    )
    if (-not $buildTools) {
        $buildTools = Get-ChildItem -LiteralPath (Join-Path $androidHome 'build-tools') -Directory -ErrorAction SilentlyContinue |
            Sort-Object Name -Descending |
            Select-Object -First 1 -ExpandProperty FullName
    }
    if (-not $buildTools) {
        throw 'Android build-tools were not found. Install build-tools;35.0.0.'
    }
    $apksigner = Join-Path $buildTools 'apksigner.bat'
    $aapt2 = Join-Path $buildTools 'aapt2.exe'
    if (-not (Test-Path -LiteralPath $apksigner) -or -not (Test-Path -LiteralPath $aapt2)) {
        throw "apksigner.bat or aapt2.exe is missing in $buildTools."
    }

    $dx = Find-ExistingPath @(
        $env:SALARYCALC_DX,
        (Join-Path $toolsHome 'dx\dx.exe')
    )
    if (-not $dx) {
        throw 'Dioxus CLI 0.6.3 was not found. Set SALARYCALC_DX.'
    }
    $dxVersion = Invoke-Capture -FilePath $dx -ArgumentList @('--version')
    if ($dxVersion.ExitCode -ne 0 -or $dxVersion.Output -notmatch '(?m)^dioxus 0\.6\.3\b') {
        throw "Dioxus CLI 0.6.3 is required, got: $($dxVersion.Output)"
    }

    $bundletool = Find-ExistingPath @(
        $env:SALARYCALC_BUNDLETOOL,
        (Join-Path $toolsHome 'bundletool\bundletool-all-1.17.2.jar'),
        (Join-Path $toolsHome 'downloads\bundletool-all-1.17.2.jar')
    )
    if (-not $bundletool) {
        throw 'bundletool 1.17.2 was not found. Set SALARYCALC_BUNDLETOOL.'
    }

    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
    $cargo = Join-Path $cargoHome 'bin\cargo.exe'
    if (-not (Test-Path -LiteralPath $cargo)) {
        throw "cargo.exe was not found at $cargo. Install Rust with rustup."
    }
    $w64Bin = Join-Path $toolsHome 'w64devkit\w64devkit\bin'

    return [pscustomobject]@{
        JavaHome     = $javaHome
        Java         = $java
        AndroidHome  = $androidHome
        Adb          = $adb
        NdkHome      = $ndkHome
        NdkBin       = $ndkBin
        Clang        = $clang
        ReadElf      = Join-Path $ndkBin 'llvm-readelf.exe'
        BuildTools   = $buildTools
        ApkSigner    = $apksigner
        Aapt2        = $aapt2
        Dx           = $dx
        Bundletool   = $bundletool
        CargoHome    = $cargoHome
        Cargo        = $cargo
        W64Bin       = $w64Bin
    }
}

$tools = Resolve-Toolchain

$env:JAVA_HOME = $tools.JavaHome
$env:ANDROID_HOME = $tools.AndroidHome
$env:ANDROID_SDK_ROOT = $tools.AndroidHome
$env:ANDROID_NDK_HOME = $tools.NdkHome
$env:NDK_HOME = $tools.NdkHome
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = $tools.Clang
# Dioxus 0.6.3 sets these flags itself while invoking Cargo. Our explicit
# pre-build must pass the same flags, in particular --export-dynamic, or the
# JNI entry points are removed before Dioxus copies the executable.
$env:RUSTFLAGS = "-Clinker=$($tools.Clang) -Clink-arg=-landroid -Clink-arg=-llog -Clink-arg=-lOpenSLES -Clink-arg=-Wl,--export-dynamic"
$env:CC_aarch64_linux_android = $tools.Clang
$env:CXX_aarch64_linux_android = Join-Path $tools.NdkBin 'aarch64-linux-android24-clang++.cmd'
$env:AR_aarch64_linux_android = Join-Path $tools.NdkBin 'llvm-ar.exe'
$env:RANLIB_aarch64_linux_android = Join-Path $tools.NdkBin 'llvm-ranlib.exe'
$env:NO_COLOR = '1'

$pathEntries = @(
    $tools.W64Bin,
    (Join-Path $tools.CargoHome 'bin'),
    (Split-Path -Parent $tools.Dx),
    (Join-Path $tools.JavaHome 'bin'),
    (Join-Path $tools.AndroidHome 'platform-tools'),
    $tools.BuildTools
) | Where-Object { Test-Path -LiteralPath $_ }
$env:Path = ($pathEntries -join ';') + ';' + $env:Path

$logsDir = Join-Path $ProjectRoot 'artifacts\logs'
$workDir = Join-Path $ProjectRoot 'artifacts\apks'
$distDir = Join-Path $ProjectRoot 'dist'
New-Item -ItemType Directory -Force -Path $logsDir, $workDir, $distDir | Out-Null

if ($Clean) {
    foreach ($relative in @('target', 'dist', 'artifacts\apks')) {
        $candidate = Join-Path $ProjectRoot $relative
        if (Test-Path -LiteralPath $candidate) {
            $full = [IO.Path]::GetFullPath($candidate)
            if (-not $full.StartsWith($ProjectRoot + '\', [StringComparison]::OrdinalIgnoreCase)) {
                throw "Refusing to clean a path outside the project: $full"
            }
            Remove-Item -LiteralPath $full -Recurse -Force
        }
    }
    New-Item -ItemType Directory -Force -Path $logsDir, $workDir, $distDir | Out-Null
}

$apkPath = Join-Path $distDir 'salary-calc.apk'
$stageDir = Join-Path $workDir "stage-$Stamp"
New-Item -ItemType Directory -Force -Path $stageDir | Out-Null
$stagedApk = Join-Path $stageDir 'salary-calc.apk'

# Private release material is never stored in the repository. Supply a local
# PKCS12 keystore through -KeystorePath / SALARYCOLLECTOR_KEYSTORE and keep its
# passwords only in process environment variables for the duration of a build.
if (-not $KeystorePath) {
    $KeystorePath = Join-Path $env:LOCALAPPDATA 'SalaryCollector\signing\salary-collector-release.p12'
}
if (-not $KeyAlias) {
    $KeyAlias = 'salarycollector-release'
}
$keystorePath = [IO.Path]::GetFullPath($KeystorePath)
$protectedRoot = [IO.Path]::GetFullPath((Join-Path $env:LOCALAPPDATA 'SalaryCollector'))
if ($keystorePath.StartsWith($ProjectRoot + '\', [StringComparison]::OrdinalIgnoreCase)) {
    throw 'Refusing to use a release keystore stored inside the project or Git working tree.'
}
if (-not (Test-Path -LiteralPath $keystorePath -PathType Leaf)) {
    throw "Release keystore was not found at $keystorePath."
}
$storePassword = $env:SALARYCOLLECTOR_STORE_PASSWORD
$keyPassword = $env:SALARYCOLLECTOR_KEY_PASSWORD
if (-not $storePassword -or -not $keyPassword) {
    throw 'Signing passwords are missing. Set SALARYCOLLECTOR_STORE_PASSWORD and SALARYCOLLECTOR_KEY_PASSWORD only for this process.'
}
# Do not leak the secrets into Cargo, Dioxus, Gradle or other child processes.
$env:SALARYCOLLECTOR_STORE_PASSWORD = $null
$env:SALARYCOLLECTOR_KEY_PASSWORD = $null
$signing = [ordered]@{
    jks_password = $storePassword
    key_password = $keyPassword
}
if (-not $signing['jks_password'] -or -not $signing['key_password']) {
    throw 'Signing passwords must not be empty.'
}

$buildStarted = Get-Date
$cargoLog = Join-Path $logsDir "build-$Stamp-cargo.log"
$dxOutLog = Join-Path $logsDir "build-$Stamp-dx.stdout.log"
$dxErrLog = Join-Path $logsDir "build-$Stamp-dx.stderr.log"
$gradleLog = Join-Path $logsDir "build-$Stamp-gradle.log"
$bundleLog = Join-Path $logsDir "build-$Stamp-bundletool.log"
$verifyLog = Join-Path $logsDir "build-$Stamp-verify.log"
$configLog = Join-Path $logsDir "build-$Stamp-configChanges.log"

Push-Location -LiteralPath $ProjectRoot
try {
    Write-Host '[1/5] Compiling Rust for Android (release)...'
    Invoke-Logged -FilePath $tools.Cargo -ArgumentList @(
        'build', '--locked', '--release', '--target', $Target,
        '--features', 'dioxus/mobile', '--bin', 'salary-calc'
    ) -LogPath $cargoLog -Step 'Cargo build' | Out-Null

    $nativeExe = Join-Path $ProjectRoot "target\$Target\release\salary-calc"
    if (-not (Test-Path -LiteralPath $nativeExe)) {
        throw "Cargo reported success, but the Android executable is missing: $nativeExe"
    }
    $nativeSymbols = Invoke-Logged -FilePath $tools.ReadElf -ArgumentList @(
        '--dyn-syms', $nativeExe
    ) -LogPath (Join-Path $logsDir "build-$Stamp-symbols.log") -Step 'llvm-readelf --dyn-syms'
    Assert-JniExports -ReadElfOutput $nativeSymbols -ArtifactDescription $nativeExe

    Write-Host '[2/5] Generating Android project, patching configChanges and building release...'
    $androidProjectDir = Join-Path $ProjectRoot 'target\dx\salary-calc\release\android\app'
    # Dioxus reuses this generated project. Remove it before `dx build` so its
    # own debug resource merge cannot see PNG icons copied by an earlier run
    # next to freshly generated WebP defaults.
    if (Test-Path -LiteralPath $androidProjectDir) {
        Remove-Item -LiteralPath $androidProjectDir -Recurse -Force
    }
    Invoke-DxLogged -FilePath $tools.Dx -ArgumentList @(
        'build', '--platform', 'android', '--release', '--target', $Target
    ) -StdOutPath $dxOutLog -StdErrPath $dxErrLog -Step 'Dioxus build'

    $generatedManifest = Join-Path $androidProjectDir 'app\src\main\AndroidManifest.xml'
    Set-AndroidManifestConfigChanges -ManifestPath $generatedManifest -ConfigChanges $RequiredConfigChanges
    Set-AndroidManifestHardening -ManifestPath $generatedManifest
    Set-AndroidShareProvider -ManifestPath $generatedManifest
    Set-AndroidGradleVersion `
        -GradlePath (Join-Path $androidProjectDir 'app\build.gradle.kts') `
        -ExpectedApplicationId $ExpectedPackage `
        -VersionCode $ExpectedVersionCode `
        -VersionName $ExpectedVersionName
    Install-AndroidResources `
        -GeneratedResDir (Join-Path $androidProjectDir 'app\src\main\res') `
        -SourceResDir (Join-Path $ProjectRoot 'android\res')
    $mainActivitySource = Join-Path $ProjectRoot 'android\MainActivity.kt'
    $generatedKotlinDir = Join-Path $androidProjectDir 'app\src\main\kotlin\dev\dioxus\main'
    foreach ($sourceName in @('MainActivity.kt', 'TimesheetShare.kt')) {
        $kotlinSource = Join-Path $ProjectRoot "android\$sourceName"
        if (-not (Test-Path -LiteralPath $kotlinSource)) {
            throw "Android Kotlin source was not found at $kotlinSource."
        }
        Copy-Item -LiteralPath $kotlinSource -Destination (Join-Path $generatedKotlinDir $sourceName) -Force
    }
    $generatedMainActivity = Join-Path $generatedKotlinDir 'MainActivity.kt'
    $mainActivityText = Get-Content -LiteralPath $generatedMainActivity -Raw
    if ($mainActivityText -notmatch 'override\s+fun\s+onDestroy\s*\(' -or
        $mainActivityText -notmatch 'Process\.killProcess\s*\(\s*Process\.myPid\s*\(\s*\)\s*\)') {
        throw "MainActivity.kt was not copied correctly to $generatedMainActivity."
    }
    if ($mainActivityText -notmatch 'shareTimesheetPoster') {
        throw 'MainActivity.kt is missing the timesheet share JNI entry point.'
    }
    $proguardPath = Join-Path $androidProjectDir 'app\proguard-rules.pro'
    $shareKeepRules = @'

# Salary/collector: Rust calls these members by name through JNI even in the
# R8-minified release build.
-keepclassmembers class dev.dioxus.main.MainActivity {
    public int shareTimesheetPoster(java.lang.String);
}
-keep class dev.dioxus.main.TimesheetShare { *; }
'@
    if (-not (Test-Path -LiteralPath $proguardPath)) {
        throw "Generated R8 rules were not found at $proguardPath."
    }
    $proguardText = Get-Content -LiteralPath $proguardPath -Raw
    if ($proguardText -notmatch 'shareTimesheetPoster') {
        [IO.File]::AppendAllText($proguardPath, $shareKeepRules, (New-Object System.Text.UTF8Encoding($false)))
    }

    # The launcher overlay moves foreground/background resources between
    # qualifier folders. Gradle's incremental resource merger can retain the
    # old folder map, so rebuild its app intermediates from a clean state.
    $gradleAppBuildDir = Join-Path $androidProjectDir 'app\build'
    if (Test-Path -LiteralPath $gradleAppBuildDir) {
        Remove-Item -LiteralPath $gradleAppBuildDir -Recurse -Force
    }

    Push-Location -LiteralPath $androidProjectDir
    try {
        Invoke-Logged -FilePath $env:ComSpec -ArgumentList @(
            '/d', '/c', 'gradlew.bat', '--no-daemon', 'bundleRelease'
        ) -LogPath $gradleLog -Step 'Gradle bundleRelease' | Out-Null
    }
    finally {
        Pop-Location
    }

    $aabCandidates = @(
        Get-ChildItem -LiteralPath (Join-Path $ProjectRoot 'target\dx') -Recurse -File -Filter '*.aab' |
            Where-Object {
                $_.FullName -match '\\outputs\\bundle\\release\\' -and
                $_.LastWriteTime -ge $buildStarted.AddSeconds(-5)
            } | Sort-Object LastWriteTime -Descending
    )
    if ($aabCandidates.Count -eq 0) {
        throw "Gradle bundleRelease finished, but no fresh release AAB was found. See $gradleLog"
    }
    if ($aabCandidates.Count -gt 1) {
        throw "More than one fresh AAB was found; refusing to guess: $($aabCandidates.FullName -join ', ')"
    }
    $aabPath = $aabCandidates[0].FullName

    Write-Host '[3/5] Converting AAB to a signed universal APK...'
    $apksPath = Join-Path $workDir "salary-calc-$Stamp.apks"
    $secretsDir = Join-Path ([IO.Path]::GetTempPath()) ('salary-calc-sign-' + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Force -Path $secretsDir | Out-Null
    $ksPasswordFile = Join-Path $secretsDir 'ks-password.txt'
    $keyPasswordFile = Join-Path $secretsDir 'key-password.txt'
    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    try {
        # bundletool 1.17.2 supports pass:/file:, not env:. Put the secrets in
        # short-lived files and pass only their paths in process arguments.
        [IO.File]::WriteAllText($ksPasswordFile, $signing['jks_password'], $utf8NoBom)
        [IO.File]::WriteAllText($keyPasswordFile, $signing['key_password'], $utf8NoBom)
        Invoke-Logged -FilePath $tools.Java -ArgumentList @(
            '-jar', $tools.Bundletool, 'build-apks',
            "--bundle=$aabPath", "--output=$apksPath", '--mode=universal',
            "--ks=$keystorePath",
            "--ks-pass=file:$ksPasswordFile",
            "--key-pass=file:$keyPasswordFile",
            "--ks-key-alias=$KeyAlias",
            '--overwrite'
        ) -LogPath $bundleLog -Step 'bundletool' | Out-Null
    }
    finally {
        Remove-Item -LiteralPath $secretsDir -Recurse -Force -ErrorAction SilentlyContinue
    }
    if (-not (Test-Path -LiteralPath $apksPath)) {
        throw "bundletool did not produce $apksPath"
    }

    $zipPath = "$apksPath.zip"
    $extractDir = Join-Path $workDir "extract-$Stamp"
    Copy-Item -LiteralPath $apksPath -Destination $zipPath -Force
    Expand-Archive -LiteralPath $zipPath -DestinationPath $extractDir -Force
    $universalApk = Join-Path $extractDir 'universal.apk'
    if (-not (Test-Path -LiteralPath $universalApk)) {
        throw "Universal APK was not found inside $apksPath"
    }
    Copy-Item -LiteralPath $universalApk -Destination $stagedApk -Force

    Write-Host '[4/5] Verifying signature, package id, ABI and packaged JNI exports...'
    $verifyOutput = Invoke-Logged -FilePath $tools.ApkSigner -ArgumentList @(
        'verify', '--verbose', '--print-certs', $stagedApk
    ) -LogPath $verifyLog -Step 'apksigner verify'
    if ($verifyOutput -notmatch '(?m)^Verifies\s*$') {
        throw "apksigner did not report a valid signature. See $verifyLog"
    }
    if ($verifyOutput -notmatch 'APK Signature Scheme v[23].*: true') {
        throw "No APK Signature Scheme v2/v3 signature was confirmed. See $verifyLog"
    }
    if ($verifyOutput -notmatch '(?m)^Number of signers:\s*1\s*$') {
        throw "Expected exactly one release signer. See $verifyLog"
    }
    if ($verifyOutput -notmatch 'Signer #1 key algorithm:\s*RSA' -or
        $verifyOutput -notmatch 'Signer #1 key size \(bits\):\s*4096') {
        throw "The APK is not signed with the expected RSA-4096 release key. See $verifyLog"
    }
    $signerMatches = [regex]::Matches($verifyOutput, 'certificate SHA-256 digest:\s*([0-9a-fA-F]+)')
    if ($signerMatches.Count -ne 1) {
        throw "Expected one signer certificate fingerprint. See $verifyLog"
    }
    $signerDigest = $signerMatches[0].Groups[1].Value.ToLowerInvariant()
    if ($signerDigest -ne $ExpectedSignerSha256) {
        throw "Unexpected signer certificate SHA-256 '$signerDigest'. Expected pinned fingerprint '$ExpectedSignerSha256'."
    }

    $badgingLog = Join-Path $logsDir "build-$Stamp-badging.log"
    $badging = Invoke-Logged -FilePath $tools.Aapt2 -ArgumentList @(
        'dump', 'badging', $stagedApk
    ) -LogPath $badgingLog -Step 'aapt2 dump badging'
    $packageMatch = [regex]::Match($badging, "package: name='([^']+)'")
    $actualPackage = if ($packageMatch.Success) { $packageMatch.Groups[1].Value } else { '' }
    if ($actualPackage -ne $ExpectedPackage) {
        throw "Unexpected package id '$actualPackage'; expected '$ExpectedPackage'."
    }
    $actualVersionCode = [regex]::Match($badging, "versionCode='([^']+)'").Groups[1].Value
    $actualVersionName = [regex]::Match($badging, "versionName='([^']+)'").Groups[1].Value
    if ($actualVersionCode -ne $ExpectedVersionCode -or $actualVersionName -ne $ExpectedVersionName) {
        throw "Unexpected Android version $actualVersionCode/$actualVersionName; expected $ExpectedVersionCode/$ExpectedVersionName."
    }
    if ($badging -notmatch "native-code:.*arm64-v8a") {
        throw 'The APK does not contain the arm64-v8a native library.'
    }
    $resourcesLog = Join-Path $logsDir "build-$Stamp-resources.log"
    $resources = Invoke-Logged -FilePath $tools.Aapt2 -ArgumentList @(
        'dump', 'resources', $stagedApk
    ) -LogPath $resourcesLog -Step 'aapt2 dump resources'
    Assert-ApkBranding `
        -Badging $badging `
        -Resources $resources `
        -ExpectedLabel $ExpectedAppName `
        -ArtifactDescription $stagedApk
    $compiledManifest = Invoke-Logged -FilePath $tools.Aapt2 -ArgumentList @(
        'dump', 'xmltree', $stagedApk, '--file', 'AndroidManifest.xml'
    ) -LogPath $configLog -Step 'aapt2 dump xmltree AndroidManifest.xml'
    Assert-ApkConfigChanges -XmlTree $compiledManifest -ArtifactDescription $stagedApk
    Assert-ApkOfflineAndSecurity -XmlTree $compiledManifest -ArtifactDescription $stagedApk

    $finalApkZip = Join-Path $workDir "final-apk-$Stamp.zip"
    $finalApkDir = Join-Path $workDir "final-apk-$Stamp"
    Copy-Item -LiteralPath $stagedApk -Destination $finalApkZip -Force
    Expand-Archive -LiteralPath $finalApkZip -DestinationPath $finalApkDir -Force
    $packagedLib = Join-Path $finalApkDir 'lib\arm64-v8a\libdioxusmain.so'
    if (-not (Test-Path -LiteralPath $packagedLib)) {
        throw "The packaged arm64-v8a native library is missing from $finalApkDir."
    }
    $packagedSymbols = Invoke-Logged -FilePath $tools.ReadElf -ArgumentList @(
        '--dyn-syms', $packagedLib
    ) -LogPath (Join-Path $logsDir "build-$Stamp-packaged-symbols.log") -Step 'llvm-readelf --dyn-syms (packaged library)'
    Assert-JniExports -ReadElfOutput $packagedSymbols -ArtifactDescription $packagedLib

    # Publish only after every artifact check has passed. A failed rebuild
    # leaves the previous dist\salary-calc.apk untouched.
    $publishTemp = Join-Path $distDir ".salary-calc-$Stamp.tmp"
    Copy-Item -LiteralPath $stagedApk -Destination $publishTemp -Force
    try {
        if (Test-Path -LiteralPath $apkPath) {
            $backupTemp = Join-Path $distDir ('.salary-calc-' + [Guid]::NewGuid().ToString('N') + '.bak')
            try {
                [IO.File]::Replace($publishTemp, $apkPath, $backupTemp)
            }
            finally {
                Remove-Item -LiteralPath $backupTemp -Force -ErrorAction SilentlyContinue
            }
        }
        else {
            [IO.File]::Move($publishTemp, $apkPath)
        }
    }
    finally {
        if (Test-Path -LiteralPath $publishTemp) {
            Remove-Item -LiteralPath $publishTemp -Force -ErrorAction SilentlyContinue
        }
    }

    $sha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $apkPath).Hash.ToLowerInvariant()
    $apkSize = (Get-Item -LiteralPath $apkPath).Length
    Write-Host "APK: $apkPath"
    Write-Host "SHA-256: $sha256"
    Write-Host "Signer certificate SHA-256: $signerDigest"

    if ($Install) {
        Write-Host '[5/5] Installing on the connected Android device...'
        $devicesResult = Invoke-Capture -FilePath $tools.Adb -ArgumentList @('devices', '-l')
        if ($devicesResult.ExitCode -ne 0) {
            throw "adb devices failed: $($devicesResult.Output)"
        }
        $deviceRows = @()
        foreach ($line in ($devicesResult.Output -split "`r?`n")) {
            $deviceMatch = [regex]::Match($line, '^(\S+)\s+(device|unauthorized|offline|recovery|sideload)\b')
            if ($deviceMatch.Success) {
                $deviceRows += [pscustomobject]@{
                    Serial = $deviceMatch.Groups[1].Value
                    State  = $deviceMatch.Groups[2].Value
                }
            }
        }
        if ($Serial) {
            $selected = @($deviceRows | Where-Object { $_.Serial -eq $Serial })
            if ($selected.Count -eq 0) {
                $known = if ($deviceRows.Count) { ($deviceRows | ForEach-Object { "$($_.Serial) [$($_.State)]" }) -join ', ' } else { 'none' }
                throw "Device $Serial is not connected. Connected devices: $known"
            }
            if ($selected[0].State -ne 'device') {
                throw "Device $Serial is '$($selected[0].State)', not authorized. Unlock the phone and accept the USB debugging prompt."
            }
        }
        else {
            $selected = @($deviceRows | Where-Object { $_.State -eq 'device' })
            if ($selected.Count -eq 0) {
                $states = if ($deviceRows.Count) { ($deviceRows | ForEach-Object { "$($_.Serial) [$($_.State)]" }) -join ', ' } else { 'none' }
                throw "No authorized Android device found. States: $states. Unlock the phone and accept the USB debugging prompt, or pass -Serial."
            }
            if ($selected.Count -gt 1) {
                throw "Multiple authorized devices are connected: $(($selected.Serial) -join ', '). Pass -Serial to choose one."
            }
        }
        $deviceSerial = $selected[0].Serial
        $abiList = (Invoke-Capture -FilePath $tools.Adb -ArgumentList @('-s', $deviceSerial, 'shell', 'getprop', 'ro.product.cpu.abilist')).Output
        if ($abiList -notmatch 'arm64-v8a') {
            throw "Device $deviceSerial does not support arm64-v8a (ABIs: $abiList)."
        }

        $installLog = Join-Path $logsDir "build-$Stamp-install.log"
        $installOutput = Invoke-Logged -FilePath $tools.Adb -ArgumentList @(
            '-s', $deviceSerial, 'install', '-r', $apkPath
        ) -LogPath $installLog -Step 'adb install -r'
        if ($installOutput -notmatch '(?m)^Success\s*$') {
            throw "adb did not confirm installation. See $installLog"
        }
        $model = (Invoke-Capture -FilePath $tools.Adb -ArgumentList @('-s', $deviceSerial, 'shell', 'getprop', 'ro.product.model')).Output
        $androidVersion = (Invoke-Capture -FilePath $tools.Adb -ArgumentList @('-s', $deviceSerial, 'shell', 'getprop', 'ro.build.version.release')).Output
        Write-Host "Installed $ExpectedPackage on $model (Android $androidVersion, serial $deviceSerial)."
        Write-Host "Install log: $installLog"
    }

    Write-Host "Build completed in $([math]::Round(((Get-Date) - $buildStarted).TotalSeconds)) s."
}
finally {
    Pop-Location
}
