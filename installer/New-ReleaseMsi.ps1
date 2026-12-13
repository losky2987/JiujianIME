[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [ValidateSet('AMD64', 'ARM64')]
    [string] $Architecture,

    [Parameter(Mandatory)]
    [string[]] $Files,

    [Parameter(Mandatory)]
    [ValidatePattern('^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.+-]+)?$')]
    [string] $Version,

    [Parameter(Mandatory)]
    [string] $OutputPath
)

$ErrorActionPreference = 'Stop'

function Set-SummaryProperty($Summary, [int] $Id, $Value) {
    [void] $Summary.GetType().InvokeMember('Property', 'SetProperty', $null, $Summary, @($Id, $Value))
}

function Invoke-MsiSql([string] $Sql, $Record = $null) {
    $view = $database.OpenView($Sql)
    try {
        if ($null -eq $Record) {
            $view.Execute()
        } else {
            $view.Execute($Record)
        }
    } finally {
        $view.Close()
        [void] [Runtime.InteropServices.Marshal]::FinalReleaseComObject($view)
    }
}

function Add-MsiSequence([string] $Table, [System.Collections.IDictionary] $Actions) {
    Invoke-MsiSql "CREATE TABLE $Table (Action CHAR(72) NOT NULL, Condition CHAR(255), Sequence SHORT NOT NULL PRIMARY KEY Action)"
    foreach ($action in $Actions.Keys) {
        Invoke-MsiSql "INSERT INTO $Table (Action, Sequence) VALUES ('$action', $($Actions[$action]))"
    }
}

$binaries = @(Get-Item -LiteralPath $Files)
$baseName = "JiujianIME.Base.$Architecture.dll"
$engineName = "JiujianIME.Engine.$Architecture.dll"
$dictionaryName = "JiujianIME.Engine.$Architecture.dict"
$base = $binaries | Where-Object Name -EQ $baseName | Select-Object -First 1
if ($null -eq $base -or $base.VersionInfo.OriginalFilename -ne $baseName -or $base.VersionInfo.IsDebug) {
    throw "Invalid or missing Release Base DLL for $Architecture."
}
$engine = $binaries | Where-Object Name -EQ $engineName | Select-Object -First 1
if ($null -eq $engine -or $engine.VersionInfo.OriginalFilename -ne $engineName -or $engine.VersionInfo.IsDebug) {
    throw "Invalid or missing Release Engine DLL for $Architecture."
}
if ($dictionaryName -notin $binaries.Name) { throw "Missing Engine dictionary for $Architecture." }
$productVersion = ($Version -split '[-+]', 2)[0]
$msiVersion = [version] $productVersion
if ($msiVersion.Major -gt 255 -or $msiVersion.Minor -gt 255 -or $msiVersion.Build -gt 65535) {
    throw "Version $Version exceeds the limits of Windows Installer."
}

if ($Architecture -eq 'AMD64') {
    $template = 'x64;1033'
    $productCode = '{0A047BED-8EE3-4324-84D3-D9BA7F063955}'
    $componentId = '{DF4AD0B4-8E51-4B65-90A4-227EF5F1C629}'
    $engineComponentId = '{CCD1EE11-8FDA-4278-A2C4-A32CBCA868A6}'
} else {
    $template = 'Arm64;1033'
    $productCode = '{B89953CE-824A-4904-9A2D-9F4BB4CF5BC0}'
    $componentId = '{C78D3E76-CA99-4BF2-884E-AE7BFB6E1F44}'
    $engineComponentId = '{EC8343DD-D962-4E36-8A8F-A5318B657C98}'
}

$work = Split-Path -LiteralPath $OutputPath
$cabinet = Join-Path $work 'release.cab'
$ddf = Join-Path $work 'release.ddf'
$entries = for ($index = 0; $index -lt $binaries.Count; $index++) {
    $binary = $binaries[$index]
    $sequence = $index + 1
    $id = "Payload$sequence"
    Copy-Item -LiteralPath $binary.FullName -Destination (Join-Path $work $id)
    [pscustomobject] @{
        File = $binary
        Id = $id
        Sequence = $sequence
        ShortName = 'JJ{0:D6}{1}' -f $sequence, $binary.Extension.ToUpperInvariant()
    }
}
$directives = @(
    '.Set CabinetNameTemplate=release.cab'
    '.Set DiskDirectoryTemplate=.'
    '.Set MaxDiskSize=0'
    '.Set Cabinet=ON'
    '.Set Compress=ON'
    '.Set CompressionType=MSZIP'
)
$directives + @($entries.Id) | Set-Content -LiteralPath $ddf -Encoding Ascii
Push-Location $work
try {
    & makecab.exe /F $ddf | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "MakeCab could not compress the $Architecture release files." }
} finally {
    Pop-Location
}

$installer = New-Object -ComObject WindowsInstaller.Installer
$database = $null
$summary = $null
$record = $null
try {
    $database = $installer.OpenDatabase($OutputPath, 3)
    Invoke-MsiSql 'CREATE TABLE Property (Property CHAR(72) NOT NULL, Value LONGCHAR NOT NULL LOCALIZABLE PRIMARY KEY Property)'
    $properties = @{
        ProductCode = $productCode
        ProductLanguage = '1033'
        ProductName = "JiujianIME ($Architecture)"
        ProductVersion = $productVersion
        Manufacturer = 'JiujianIME'
        ARPNOMODIFY = '1'
    }
    foreach ($entry in $properties.GetEnumerator()) {
        Invoke-MsiSql "INSERT INTO Property (Property, Value) VALUES ('$($entry.Key)', '$($entry.Value)')"
    }

    Invoke-MsiSql 'CREATE TABLE Directory (Directory CHAR(72) NOT NULL, Directory_Parent CHAR(72), DefaultDir CHAR(255) NOT NULL LOCALIZABLE PRIMARY KEY Directory)'
    Invoke-MsiSql "INSERT INTO Directory (Directory, DefaultDir) VALUES ('TARGETDIR', 'SourceDir')"
    Invoke-MsiSql "INSERT INTO Directory (Directory, Directory_Parent, DefaultDir) VALUES ('LocalAppDataFolder', 'TARGETDIR', '.')"
    Invoke-MsiSql "INSERT INTO Directory (Directory, Directory_Parent, DefaultDir) VALUES ('INSTALLDIR', 'LocalAppDataFolder', 'JIUJIA~1|JiujianIME')"

    Invoke-MsiSql 'CREATE TABLE Component (Component CHAR(72) NOT NULL, ComponentId CHAR(38), Directory_ CHAR(72) NOT NULL, Attributes SHORT NOT NULL, Condition CHAR(255), KeyPath CHAR(72) PRIMARY KEY Component)'
    Invoke-MsiSql "INSERT INTO Component (Component, ComponentId, Directory_, Attributes, KeyPath) VALUES ('Base', '$componentId', 'INSTALLDIR', 260, 'BaseInstallPath')"
    $engineFileId = ($entries | Where-Object { $_.File.Name -eq $engineName }).Id
    Invoke-MsiSql "INSERT INTO Component (Component, ComponentId, Directory_, Attributes, KeyPath) VALUES ('Engine', '$engineComponentId', 'INSTALLDIR', 256, '$engineFileId')"
    Invoke-MsiSql 'CREATE TABLE Registry (Registry CHAR(72) NOT NULL, Root SHORT NOT NULL, `Key` CHAR(255) NOT NULL LOCALIZABLE, Name CHAR(255) LOCALIZABLE, Value LONGCHAR LOCALIZABLE, Component_ CHAR(72) NOT NULL PRIMARY KEY Registry)'
    Invoke-MsiSql ('INSERT INTO Registry (Registry, Root, `Key`, Name, Value, Component_) VALUES (''BaseInstallPath'', 1, ''Software\JiujianIME\Installer'', ''{0}'', ''[INSTALLDIR]'', ''Base'')' -f $Architecture)
    Invoke-MsiSql 'CREATE TABLE Feature (Feature CHAR(38) NOT NULL, Feature_Parent CHAR(38), Title CHAR(64) LOCALIZABLE, Description CHAR(255) LOCALIZABLE, Display SHORT, Level SHORT NOT NULL, Directory_ CHAR(72), Attributes SHORT NOT NULL PRIMARY KEY Feature)'
    Invoke-MsiSql "INSERT INTO Feature (Feature, Title, Display, Level, Attributes) VALUES ('Base', 'JiujianIME', 1, 1, 0)"
    Invoke-MsiSql 'CREATE TABLE FeatureComponents (Feature_ CHAR(38) NOT NULL, Component_ CHAR(72) NOT NULL PRIMARY KEY Feature_, Component_)'
    Invoke-MsiSql "INSERT INTO FeatureComponents (Feature_, Component_) VALUES ('Base', 'Base')"
    Invoke-MsiSql "INSERT INTO FeatureComponents (Feature_, Component_) VALUES ('Base', 'Engine')"

    Invoke-MsiSql 'CREATE TABLE File (File CHAR(72) NOT NULL, Component_ CHAR(72) NOT NULL, FileName CHAR(255) NOT NULL LOCALIZABLE, FileSize LONG NOT NULL, Version CHAR(72), Language CHAR(20), Attributes SHORT, Sequence SHORT NOT NULL PRIMARY KEY File)'
    foreach ($entry in $entries) {
        $binary = $entry.File
        $fileVersion = $binary.VersionInfo
        $record = $installer.CreateRecord(3)
        try {
            $record.StringData(1) = "$($entry.ShortName)|$($binary.Name)"
            if ($fileVersion.FileVersion) {
                $record.StringData(2) = '{0}.{1}.{2}.{3}' -f $fileVersion.FileMajorPart,
                    $fileVersion.FileMinorPart, $fileVersion.FileBuildPart, $fileVersion.FilePrivatePart
            }
            if ($binary.Name -in @($baseName, $engineName)) { $record.StringData(3) = '2052' }
            $component = if ($binary.Name -in @($engineName, $dictionaryName)) { 'Engine' } else { 'Base' }
            Invoke-MsiSql "INSERT INTO File (File, Component_, FileName, FileSize, Version, Language, Attributes, Sequence) VALUES ('$($entry.Id)', '$component', ?, $($binary.Length), ?, ?, 16384, $($entry.Sequence))" $record
        } finally {
            [void] [Runtime.InteropServices.Marshal]::FinalReleaseComObject($record)
            $record = $null
        }
    }
    Invoke-MsiSql 'CREATE TABLE Media (DiskId SHORT NOT NULL, LastSequence SHORT NOT NULL, DiskPrompt CHAR(64) LOCALIZABLE, Cabinet CHAR(255), VolumeLabel CHAR(32), Source CHAR(72) PRIMARY KEY DiskId)'
    Invoke-MsiSql "INSERT INTO Media (DiskId, LastSequence, Cabinet) VALUES (1, $($entries.Count), '#release.cab')"

    Add-MsiSequence 'InstallExecuteSequence' ([ordered] @{
        CostInitialize = 800; FileCost = 900; CostFinalize = 1000; InstallValidate = 1400
        InstallInitialize = 1500; ProcessComponents = 1600; UnpublishFeatures = 1800
        RemoveRegistryValues = 2600; RemoveFiles = 3500; InstallFiles = 4000; WriteRegistryValues = 5000
        RegisterUser = 6000; RegisterProduct = 6100
        PublishFeatures = 6300; PublishProduct = 6400; InstallFinalize = 6600
    })
    Add-MsiSequence 'AdminExecuteSequence' ([ordered] @{
        CostInitialize = 800; FileCost = 900; CostFinalize = 1000; InstallValidate = 1400
        InstallInitialize = 1500; InstallAdminPackage = 3900; InstallFiles = 4000
        InstallFinalize = 6600
    })
    Add-MsiSequence 'InstallUISequence' ([ordered] @{ ExecuteAction = 1300 })
    Add-MsiSequence 'AdminUISequence' ([ordered] @{ ExecuteAction = 1300 })

    $record = $installer.CreateRecord(1)
    $record.SetStream(1, $cabinet)
    Invoke-MsiSql 'INSERT INTO `_Streams` (`Name`, `Data`) VALUES (''release.cab'', ?)' $record

    $summary = $database.GetType().InvokeMember('SummaryInformation', 'GetProperty', $null, $database, @(10))
    Set-SummaryProperty $summary 1 1252
    Set-SummaryProperty $summary 2 'Installation Database'
    Set-SummaryProperty $summary 3 "JiujianIME ($Architecture)"
    Set-SummaryProperty $summary 4 'JiujianIME'
    Set-SummaryProperty $summary 7 $template
    Set-SummaryProperty $summary 9 ([guid]::NewGuid().ToString('B').ToUpperInvariant())
    Set-SummaryProperty $summary 14 500
    Set-SummaryProperty $summary 15 10
    Set-SummaryProperty $summary 19 2
    $summary.Persist()
    $database.Commit()
} finally {
    foreach ($object in @($record, $summary, $database, $installer)) {
        if ($null -ne $object) { [void] [Runtime.InteropServices.Marshal]::FinalReleaseComObject($object) }
    }
}
