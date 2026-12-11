[CmdletBinding()]
param(
    [ValidateNotNullOrEmpty()]
    [ValidateSet('AMD64', 'ARM64')]
    [string[]] $Architecture = @('AMD64', 'ARM64')
)

$ErrorActionPreference = 'Stop'
$triples = @{
    AMD64 = 'x86_64-pc-windows-msvc'
    ARM64 = 'aarch64-pc-windows-msvc'
}

$buildRoot = Join-Path $PSScriptRoot 'build'
foreach ($directory in @('debug', 'release')) {
    New-Item -Path (Join-Path $buildRoot $directory) -ItemType Directory -Force | Out-Null
}

Push-Location $PSScriptRoot
try {
    $installedTargets = @(rustup target list --installed)
    if ($LASTEXITCODE -ne 0) { throw 'Could not list installed Rust targets.' }
    $metadata = cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json
    if ($LASTEXITCODE -ne 0) { throw 'Could not read the Cargo workspace.' }
    $project = $metadata.packages | Where-Object name -CEQ 'JiujianIME' | Select-Object -First 1
    $base = $metadata.packages | Where-Object name -CEQ 'jiujianime-base' | Select-Object -First 1
    if ($null -eq $project -or $null -eq $base) { throw 'The JiujianIME and Base packages are required.' }

    $failures = [System.Collections.Generic.List[string]]::new()

    foreach ($arch in ($Architecture.ToUpperInvariant() | Select-Object -Unique)) {
        $triple = $triples[$arch]
        if ($triple -notin $installedTargets) {
            $failures.Add("$arch requires the Rust target $triple. Install it with: rustup target add $triple")
            continue
        }

        try {
            foreach ($profile in @('debug', 'release')) {
                $profileRoot = Join-Path $buildRoot $profile
                $cargoRoot = Join-Path $profileRoot 'cargo'
                $options = @(
                    'build', '--locked', '--workspace', '--target', $triple, '--target-dir', $cargoRoot,
                    '--message-format=json-render-diagnostics'
                )
                if ($profile -eq 'release') { $options += '--release' }

                $artifacts = & cargo @options | ForEach-Object { ConvertFrom-Json -InputObject $_ } |
                    Where-Object {
                        $_.reason -eq 'compiler-artifact' -and $_.package_id -cin $metadata.workspace_members -and
                        ('bin' -in $_.target.kind -or 'cdylib' -in $_.target.crate_types)
                    }
                if ($LASTEXITCODE -ne 0) { throw "Cargo $profile build failed." }

                $files = @{}
                $hasBase = $false
                foreach ($artifact in $artifacts) {
                    foreach ($path in $artifact.filenames) {
                        if ([IO.Path]::GetExtension($path) -notin @('.dll', '.exe')) { continue }
                        if ($artifact.package_id -ceq $base.id -and [IO.Path]::GetFileName($path) -eq 'jiujianime_base.dll') {
                            $name = "JiujianIME.Base.$arch.dll"
                            $destination = Join-Path $profileRoot $name
                            $hasBase = $true
                        } else {
                            $name = [IO.Path]::GetFileName($path)
                            $moduleDirectory = Join-Path $profileRoot $arch
                            New-Item -Path $moduleDirectory -ItemType Directory -Force | Out-Null
                            $destination = Join-Path $moduleDirectory $name
                        }

                        if ($files.ContainsKey($name)) { throw "Duplicate $profile module file name $name." }
                        Copy-Item -LiteralPath $path -Destination $destination -Force
                        $files[$name] = $destination
                    }
                }
                if (!$hasBase) { throw "The $profile build did not produce the Base DLL." }
                if ($profile -eq 'release') { $releaseFiles = @($files.Values | Sort-Object) }
            }

            $work = Join-Path $buildRoot ("release/installer/" + [guid]::NewGuid().ToString('N'))
            New-Item -Path $work -ItemType Directory -Force | Out-Null
            $installerName = "JiujianIME_$($project.version)_${arch}_installer"
            $package = Join-Path $work "$installerName.msi"
            $bootstrap = Join-Path $work "$installerName.exe"
            & (Join-Path $PSScriptRoot 'installer/New-ReleaseMsi.ps1') `
                -Architecture $arch -Files $releaseFiles -Version $project.version -OutputPath $package

            $variable = 'JIUJIANIME_INSTALLER_MSI'
            $oldPayload = [Environment]::GetEnvironmentVariable($variable, 'Process')
            try {
                [Environment]::SetEnvironmentVariable($variable, $package, 'Process')
                & rustc --edition 2024 --target $triple -C opt-level=s -C strip=symbols -o $bootstrap `
                    (Join-Path $PSScriptRoot 'installer/bootstrap.rs')
                if ($LASTEXITCODE -ne 0) { throw 'Could not compile the installer launcher.' }
            } finally {
                [Environment]::SetEnvironmentVariable($variable, $oldPayload, 'Process')
            }

            foreach ($installer in @($bootstrap, $package)) {
                $output = Join-Path $buildRoot ([IO.Path]::GetFileName($installer))
                Move-Item -LiteralPath $installer -Destination $output -Force
                Write-Output "Installer: $output"
            }
        } catch {
            $failures.Add("${arch}: $_")
        }
    }

    if ($failures.Count -gt 0) { throw ($failures -join [Environment]::NewLine) }
} finally {
    Pop-Location
}
