# The license check of the third party packages of the editor.
#
# The editor is a program that other people run, so the licenses of the
# packages it is built from have to be known before it is given away.
#
# Two files say what is allowed:
#
#   third_party/manifest.toml        the packages the editor depends on
#   third_party/license-policy.toml  the licenses that may be used
#
# The check does three things:
#
# 1. Completeness. Every package of Cargo.lock, direct or transitive, gets a
#    license that the policy allows or that a person has to look at. The
#    packages the editor depends on directly are written down in the manifest
#    and the manifest has to agree with the manifests of the workspace: a
#    package that is missing, a package that is not used and a version that
#    does not match are all reported.
# 2. The license of every package is judged against the allow list of the
#    policy. A copyleft is not a failure, it is a line a person has to read.
# 3. Every package that does not come from crates.io is reported, so that a
#    person can look at it.
#
# The license of a package is read from the source of the package in the
# registry of cargo, the same place cargo puts it. The name of that
# directory is different on every machine, so it is looked for instead of
# being written down.
#
# Usage:
#
#   pwsh -File tools\license-check.ps1
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\license-check.ps1
#   pwsh -File tools\license-check.ps1 -ReportPath license-report.txt
#   pwsh -File tools\license-check.ps1 -Update
#
# The exit code says what happened:
#
#   0  the check passed
#   1  the check found a problem
#   2  this machine cannot tell, the sources are not on the disk

param(
    # The file that says which packages the editor depends on.
    [string]$ManifestPath = '',

    # The file that says which licenses may be used.
    [string]$PolicyPath = '',

    # The file the report is written to, when it is wanted.
    [string]$ReportPath = '',

    # Write the manifest again from what the workspace declares now.
    [switch]$Update
)

$ErrorActionPreference = 'Stop'

try { [Console]::OutputEncoding = [System.Text.Encoding]::UTF8 } catch { }

$root = Split-Path -Parent $PSScriptRoot
if (-not $ManifestPath) { $ManifestPath = Join-Path $root 'third_party\manifest.toml' }
if (-not $PolicyPath) { $PolicyPath = Join-Path $root 'third_party\license-policy.toml' }

$report = New-Object System.Collections.Generic.List[string]
$problems = New-Object System.Collections.Generic.List[string]
$reviews = New-Object System.Collections.Generic.List[string]

function Write-Report {
    param([string]$Text)
    $report.Add($Text)
    [Console]::Out.WriteLine($Text)
}

function Add-Problem {
    param([string]$Text)
    $problems.Add($Text)
}

function Add-Review {
    param([string]$Text)
    $reviews.Add($Text)
}

# --------------------------------------------------------------- the toml ----

function ConvertFrom-TomlValue {
    param([string]$Text)

    $text = $Text.Trim()
    if ($text.Length -eq 0) { return '' }

    if ($text.StartsWith('"')) {
        $m = [regex]::Match($text, '^"((?:[^"\\]|\\.)*)"')
        if ($m.Success) {
            return ($m.Groups[1].Value -replace '\\"', '"' -replace '\\\\', '\')
        }
    }

    if ($text.StartsWith('[')) {
        $end = $text.LastIndexOf(']')
        if ($end -gt 0) {
            $inner = $text.Substring(1, $end - 1)
            $items = @()
            foreach ($m in [regex]::Matches($inner, '"((?:[^"\\]|\\.)*)"')) {
                $items += $m.Groups[1].Value
            }
            return $items
        }
    }

    if ($text -eq 'true') { return $true }
    if ($text -eq 'false') { return $false }

    return $text
}

# Reads the small part of toml that the files of this repository use: tables,
# arrays of tables and the four kinds of value that are written here.
function Read-TomlFile {
    param([string]$Path)

    if (-not (Test-Path -LiteralPath $Path)) { return $null }

    $lines = [System.IO.File]::ReadAllLines($Path)
    $root = @{}
    $current = $root
    $counters = @{}

    for ($i = 0; $i -lt $lines.Count; $i++) {
        $line = $lines[$i].Trim()
        if ($line.Length -eq 0) { continue }
        if ($line.StartsWith('#')) { continue }

        if ($line.StartsWith('[[') -and $line.EndsWith(']]')) {
            $name = $line.Substring(2, $line.Length - 4).Trim()
            if (-not $root.ContainsKey($name)) { $root[$name] = @() }
            $entry = @{}
            $root[$name] = @(@($root[$name]) + @($entry))
            $current = $entry
            continue
        }

        if ($line.StartsWith('[') -and $line.EndsWith(']')) {
            $name = $line.Substring(1, $line.Length - 2).Trim()
            $key = $name
            if ($root.ContainsKey($key)) {
                if (-not $counters.ContainsKey($key)) { $counters[$key] = 1 }
                $counters[$key] = $counters[$key] + 1
                $key = $name + '#' + $counters[$key]
            }
            $root[$key] = @{}
            $current = $root[$key]
            continue
        }

        $eq = $line.IndexOf('=')
        if ($eq -lt 0) { continue }

        $valueText = $line.Substring($eq + 1).Trim()
        if ($valueText.StartsWith('[') -and -not $valueText.Contains(']')) {
            while ($valueText.IndexOf(']') -lt 0 -and $i + 1 -lt $lines.Count) {
                $i = $i + 1
                $valueText = $valueText + ' ' + $lines[$i].Trim()
            }
        }

        $key = $line.Substring(0, $eq).Trim()
        $value = ConvertFrom-TomlValue $valueText

        # A key with a dot in it is a table inside a table, the way cargo
        # writes `anyhow.workspace = true`.
        if ($key.Contains('.')) {
            $parts = $key.Split('.')
            $table = $current
            for ($k = 0; $k -lt $parts.Count - 1; $k++) {
                $part = $parts[$k].Trim('"')
                if (-not $table.ContainsKey($part) -or $table[$part] -isnot [hashtable]) { $table[$part] = @{} }
                $table = $table[$part]
            }
            $table[$parts[$parts.Count - 1]] = $value
            continue
        }

        $current[$key] = $value
    }

    return $root
}

function Get-TomlList {
    param($Table, [string]$Key)
    if ($null -eq $Table) { return @() }
    if (-not $Table.ContainsKey($Key)) { return @() }
    $value = $Table[$Key]
    if ($null -eq $value) { return @() }
    if ($value -is [System.Array]) { return @($value) }
    return @($value)
}

# -------------------------------------------------------------- the semver ---

function ConvertTo-Semver {
    param([string]$Version)

    $text = $Version.Trim()
    $pre = ''

    $dash = $text.IndexOf('-')
    if ($dash -ge 0) {
        $pre = $text.Substring($dash + 1)
        $text = $text.Substring(0, $dash)
    }

    $plus = $text.IndexOf('+')
    if ($plus -ge 0) { $text = $text.Substring(0, $plus) }

    $parts = $text.Split('.')
    $major = 0
    $minor = 0
    $patch = 0
    if ($parts.Count -gt 0) { $major = [int]$parts[0] }
    if ($parts.Count -gt 1) { $minor = [int]$parts[1] }
    if ($parts.Count -gt 2) { $patch = [int]$parts[2] }

    return [pscustomobject]@{ Major = $major; Minor = $minor; Patch = $patch; Pre = $pre }
}

function Compare-Semver {
    param($A, $B)

    if ($A.Major -ne $B.Major) { if ($A.Major -lt $B.Major) { return -1 } else { return 1 } }
    if ($A.Minor -ne $B.Minor) { if ($A.Minor -lt $B.Minor) { return -1 } else { return 1 } }
    if ($A.Patch -ne $B.Patch) { if ($A.Patch -lt $B.Patch) { return -1 } else { return 1 } }
    if ($A.Pre -eq $B.Pre) { return 0 }
    if ($A.Pre -eq '') { return 1 }
    if ($B.Pre -eq '') { return -1 }
    return [string]::CompareOrdinal($A.Pre, $B.Pre)
}

function Get-CaretUpper {
    param($Base, [int]$Count)

    if ($Base.Major -gt 0) { return "$($Base.Major + 1).0.0" }
    if ($Count -le 1) { return '1.0.0' }
    if ($Base.Minor -gt 0) { return "0.$($Base.Minor + 1).0" }
    if ($Count -le 2) { return '0.1.0' }
    return "0.0.$($Base.Patch + 1)"
}

function Get-TildeUpper {
    param($Base, [int]$Count)

    if ($Count -le 1) { return "$($Base.Major + 1).0.0" }
    return "$($Base.Major).$($Base.Minor + 1).0"
}

function Test-SemverClause {
    param($Version, [string]$Clause)

    if ($Clause -eq '*') { return $true }

    $op = '^'
    $rest = $Clause
    $m = [regex]::Match($Clause, '^(>=|<=|>|<|=|\^|~)\s*(.+)$')
    if ($m.Success) {
        $op = $m.Groups[1].Value
        $rest = $m.Groups[2].Value.Trim()
    }

    $base = ConvertTo-Semver $rest
    $count = $rest.Split('.').Count
    $cmp = Compare-Semver $Version $base

    if ($op -eq '=') { return $cmp -eq 0 }
    if ($op -eq '>') { return $cmp -gt 0 }
    if ($op -eq '>=') { return $cmp -ge 0 }
    if ($op -eq '<') { return $cmp -lt 0 }
    if ($op -eq '<=') { return $cmp -le 0 }

    if ($cmp -lt 0) { return $false }

    if ($op -eq '^') {
        $upper = ConvertTo-Semver (Get-CaretUpper $base $count)
        return (Compare-Semver $Version $upper) -lt 0
    }

    if ($op -eq '~') {
        $upper = ConvertTo-Semver (Get-TildeUpper $base $count)
        return (Compare-Semver $Version $upper) -lt 0
    }

    return $false
}

function Test-SemverSatisfies {
    param([string]$Version, [string]$Requirement)

    if ([string]::IsNullOrWhiteSpace($Requirement)) { return $true }

    $version = ConvertTo-Semver $Version

    foreach ($alternative in ($Requirement -split '\|')) {
        $clauses = @()
        foreach ($clause in ($alternative -split ',')) {
            $clause = $clause.Trim()
            if ($clause -ne '') { $clauses += $clause }
        }
        if ($clauses.Count -eq 0) { return $true }

        $all = $true
        foreach ($clause in $clauses) {
            if (-not (Test-SemverClause $version $clause)) { $all = $false; break }
        }
        if ($all) { return $true }
    }

    return $false
}

# ------------------------------------------------------- the license rules ---

# Splits an expression at the words that are not inside brackets.
function Split-TopLevelWords {
    param([string]$Text, [string]$Word)

    $parts = @()
    $depth = 0
    $buffer = New-Object System.Text.StringBuilder
    $i = 0

    while ($i -lt $Text.Length) {
        $ch = $Text[$i]

        if ($ch -eq '(') { $depth = $depth + 1; [void]$buffer.Append($ch); $i = $i + 1; continue }
        if ($ch -eq ')') { $depth = $depth - 1; [void]$buffer.Append($ch); $i = $i + 1; continue }

        if ($depth -eq 0 -and ($i + $Word.Length) -le $Text.Length) {
            if ($Text.Substring($i, $Word.Length) -ceq $Word) {
                $before = ' '
                if ($i -gt 0) { $before = $Text[$i - 1] }
                $afterIndex = $i + $Word.Length
                $after = ' '
                if ($afterIndex -lt $Text.Length) { $after = $Text[$afterIndex] }
                if (-not [char]::IsLetterOrDigit($before) -and -not [char]::IsLetterOrDigit($after) -and $after -ne '-') {
                    $parts += $buffer.ToString()
                    [void]$buffer.Clear()
                    $i = $afterIndex
                    continue
                }
            }
        }

        [void]$buffer.Append($ch)
        $i = $i + 1
    }

    $parts += $buffer.ToString()
    return $parts
}

function Remove-OuterParens {
    param([string]$Text)

    $text = $Text.Trim()
    while ($text.StartsWith('(') -and $text.EndsWith(')')) {
        $depth = 0
        $matched = $true
        for ($i = 0; $i -lt $text.Length; $i++) {
            if ($text[$i] -eq '(') { $depth = $depth + 1 }
            elseif ($text[$i] -eq ')') {
                $depth = $depth - 1
                if ($depth -eq 0 -and $i -ne $text.Length - 1) { $matched = $false; break }
            }
        }
        if (-not $matched) { break }
        $text = $text.Substring(1, $text.Length - 2).Trim()
    }
    return $text
}

# Every license that is written in an expression, the ones inside brackets
# as well.
function Get-AllLicenseIds {
    param([string]$Text, $Result)

    foreach ($alternative in @(Split-TopLevelWords -Text $Text -Word 'OR')) {
        foreach ($conjunct in @(Split-TopLevelWords -Text (Remove-OuterParens $alternative) -Word 'AND')) {
            $item = (Remove-OuterParens $conjunct).Trim()
            if ($item -eq '') { continue }

            $m = [regex]::Match($item, '^(.+?)\s+WITH\s+(.+)$')
            if ($m.Success) {
                $Result.Add($item)
                $Result.Add($m.Groups[1].Value.Trim())
                continue
            }

            if ($item -match '\s(OR|AND)\s') {
                Get-AllLicenseIds -Text $item -Result $Result
                continue
            }

            $Result.Add($item)
        }
    }
}

# Says whether an expression is satisfied by the allow list. A branch with
# "OR" is satisfied when one of its licenses is allowed, a branch with "AND"
# needs every one of its licenses to be allowed.
function Test-LicenseExpression {
    param([string]$Text, [string[]]$Allow, [string[]]$Exceptions)

    foreach ($alternative in @(Split-TopLevelWords -Text $Text -Word 'OR')) {
        $branchAllowed = $true
        $branchHasItem = $false

        foreach ($conjunct in @(Split-TopLevelWords -Text (Remove-OuterParens $alternative) -Word 'AND')) {
            $item = (Remove-OuterParens $conjunct).Trim()
            if ($item -eq '') { continue }
            $branchHasItem = $true

            if ($item -match '\s(OR|AND)\s') {
                if (-not (Test-LicenseExpression -Text $item -Allow $Allow -Exceptions $Exceptions)) { $branchAllowed = $false }
                continue
            }

            if (-not (Test-LicenseAllowed -Item $item -Allow $Allow -Exceptions $Exceptions)) { $branchAllowed = $false }
        }

        if ($branchHasItem -and $branchAllowed) { return $true }
    }

    return $false
}

function Test-LicenseAllowed {
    param([string]$Item, [string[]]$Allow, [string[]]$Exceptions)

    if ($Allow -contains $Item) { return $true }

    $m = [regex]::Match($Item, '^(.+?)\s+WITH\s+(.+)$')
    if ($m.Success) {
        $base = $m.Groups[1].Value.Trim()
        $exception = $m.Groups[2].Value.Trim()
        if ($Allow -contains $base -and $Exceptions -contains $exception) { return $true }
    }

    return $false
}

# Judges one license expression against the policy.
function Get-LicenseDecision {
    param([string]$Expression, [string[]]$Allow, [string[]]$Review, [string[]]$Deny, [string[]]$Exceptions)

    if ([string]::IsNullOrWhiteSpace($Expression)) {
        return [pscustomobject]@{ Decision = 'UNKNOWN'; Mentions = @() }
    }

    $text = ($Expression -replace '\s*/\s*', ' OR ').Trim()
    $mentions = New-Object System.Collections.Generic.List[string]
    Get-AllLicenseIds -Text $text -Result $mentions

    $allowed = Test-LicenseExpression -Text $text -Allow $Allow -Exceptions $Exceptions

    if ($allowed) {
        return [pscustomobject]@{ Decision = 'ALLOW'; Mentions = @($mentions) }
    }

    foreach ($id in $mentions) {
        if ($Deny -contains $id) {
            return [pscustomobject]@{ Decision = 'DENY'; Mentions = @($mentions) }
        }
    }

    foreach ($id in $mentions) {
        if ($Review -contains $id) {
            return [pscustomobject]@{ Decision = 'REVIEW'; Mentions = @($mentions) }
        }
    }

    return [pscustomobject]@{ Decision = 'UNKNOWN'; Mentions = @($mentions) }
}

# ------------------------------------------------------------- the sources ---

function Get-CargoHome {
    if ($env:CARGO_HOME) { return $env:CARGO_HOME }
    return (Join-Path $env:USERPROFILE '.cargo')
}

# The name of the directory of the registry is different on every machine, so
# every directory that is there is used.
function Get-RegistryDirs {
    $src = Join-Path (Get-CargoHome) 'registry\src'
    if (-not (Test-Path -LiteralPath $src)) { return @() }
    return @(Get-ChildItem -LiteralPath $src -Directory -ErrorAction SilentlyContinue)
}

function Get-GitCheckoutDirs {
    $checkouts = Join-Path (Get-CargoHome) 'git\checkouts'
    if (-not (Test-Path -LiteralPath $checkouts)) { return @() }

    $dirs = @()
    foreach ($repo in @(Get-ChildItem -LiteralPath $checkouts -Directory -ErrorAction SilentlyContinue)) {
        foreach ($rev in @(Get-ChildItem -LiteralPath $repo.FullName -Directory -ErrorAction SilentlyContinue)) {
            $dirs += $rev.FullName
        }
    }
    return $dirs
}

function Get-ManifestLicense {
    param([string]$Directory)

    $manifest = Join-Path $Directory 'Cargo.toml'
    if (-not (Test-Path -LiteralPath $manifest)) { return $null }

    $text = [System.IO.File]::ReadAllText($manifest)

    $m = [regex]::Match($text, '(?m)^\s*license\s*=\s*"([^"]*)"')
    if ($m.Success) { return $m.Groups[1].Value }

    $m = [regex]::Match($text, '(?m)^\s*license\s*=\s*\[([^\]]*)\]')
    if ($m.Success) {
        $items = @()
        foreach ($im in [regex]::Matches($m.Groups[1].Value, '"([^"]*)"')) {
            $items += $im.Groups[1].Value
        }
        if ($items.Count -gt 0) { return ($items -join ' OR ') }
    }

    return $null
}

function Get-ManifestLicenseFile {
    param([string]$Directory)

    $manifest = Join-Path $Directory 'Cargo.toml'
    if (-not (Test-Path -LiteralPath $manifest)) { return $null }

    $text = [System.IO.File]::ReadAllText($manifest)
    $m = [regex]::Match($text, '(?m)^\s*license-file\s*=\s*"([^"]*)"')
    if ($m.Success) { return $m.Groups[1].Value }
    return $null
}

# Finds the directory of the source of a package, the place cargo keeps it.
function Find-PackageDirectory {
    param([string]$Name, [string]$Version, [string]$Source, $RegistryDirs, $GitDirs)

    if ($Source -like 'registry*') {
        foreach ($dir in $RegistryDirs) {
            $candidate = Join-Path $dir.FullName ($Name + '-' + $Version)
            if (Test-Path -LiteralPath $candidate) { return $candidate }
        }
        return $null
    }

    if ($Source -like 'git*') {
        foreach ($dir in $GitDirs) {
            $manifest = Join-Path $dir 'Cargo.toml'
            if (-not (Test-Path -LiteralPath $manifest)) { continue }
            $text = [System.IO.File]::ReadAllText($manifest)
            $m = [regex]::Match($text, '(?m)^\s*name\s*=\s*"([^"]*)"')
            if ($m.Success -and $m.Groups[1].Value -eq $Name) {
                $vm = [regex]::Match($text, '(?m)^\s*version\s*=\s*"([^"]*)"')
                if (-not $vm.Success -or $vm.Groups[1].Value -eq $Version) { return $dir }
            }
            # a repository may hold more than one package
            foreach ($sub in @(Get-ChildItem -LiteralPath $dir -Directory -ErrorAction SilentlyContinue)) {
                $subManifest = Join-Path $sub.FullName 'Cargo.toml'
                if (-not (Test-Path -LiteralPath $subManifest)) { continue }
                $subText = [System.IO.File]::ReadAllText($subManifest)
                $sm = [regex]::Match($subText, '(?m)^\s*name\s*=\s*"([^"]*)"')
                if ($sm.Success -and $sm.Groups[1].Value -eq $Name) {
                    $svm = [regex]::Match($subText, '(?m)^\s*version\s*=\s*"([^"]*)"')
                    if (-not $svm.Success -or $svm.Groups[1].Value -eq $Version) { return $sub.FullName }
                }
            }
        }
        return $null
    }

    return $null
}

# The name a package is written under in the manifest of the repository.
function Get-SourceKind {
    param([string]$Source)

    if ($Source -eq '') { return 'path' }
    if ($Source -eq 'registry+https://github.com/rust-lang/crates.io-index') { return 'crates.io' }

    if ($Source.StartsWith('git+')) {
        # the lock file writes the commit after a '#', the revision in the
        # address is the same commit, so the address alone is enough
        $hash = $Source.IndexOf('#')
        if ($hash -ge 0) { return $Source.Substring(0, $hash) }
        return $Source
    }

    return $Source
}

function Read-CargoLock {
    param([string]$Path)

    $packages = @()
    $current = $null

    foreach ($raw in [System.IO.File]::ReadAllLines($Path)) {
        $line = $raw.Trim()

        if ($line -eq '[[package]]') {
            if ($null -ne $current) { $packages += $current }
            $current = [pscustomobject]@{ Name = ''; Version = ''; Source = '' }
            continue
        }

        if ($null -eq $current) { continue }

        $m = [regex]::Match($line, '^name\s*=\s*"(.*)"$')
        if ($m.Success) { $current.Name = $m.Groups[1].Value; continue }
        $m = [regex]::Match($line, '^version\s*=\s*"(.*)"$')
        if ($m.Success) { $current.Version = $m.Groups[1].Value; continue }
        $m = [regex]::Match($line, '^source\s*=\s*"(.*)"$')
        if ($m.Success) { $current.Source = $m.Groups[1].Value; continue }
    }

    if ($null -ne $current) { $packages += $current }
    return $packages
}

# --------------------------------------------------------- the dependencies --

function Get-WorkspaceManifests {
    param([string]$Root)

    $files = @()
    $crates = Join-Path $Root 'crates'
    if (Test-Path -LiteralPath $crates) {
        $files = @(Get-ChildItem -LiteralPath $crates -Recurse -Depth 2 -Filter 'Cargo.toml' -File -ErrorAction SilentlyContinue |
            Where-Object { $_.FullName -notmatch '[\\/]target[\\/]' })
    }
    return $files
}

# The packages the workspace depends on directly, from the metadata of cargo.
function Get-DirectDependencies {
    param([string]$Root)

    $cargo = Get-Command cargo -ErrorAction SilentlyContinue
    if ($null -ne $cargo) {
        $raw = & cargo metadata --format-version 1 --no-deps 2>$null | Out-String
        if ($LASTEXITCODE -eq 0 -and $raw.Trim().Length -gt 0) {
            try {
                $json = $raw | ConvertFrom-Json
                $table = @{}
                foreach ($pkg in $json.packages) {
                    foreach ($dep in $pkg.dependencies) {
                        if ($null -eq $dep.source) { continue }
                        if (-not $table.ContainsKey($dep.name)) {
                            $table[$dep.name] = [pscustomobject]@{
                                Name = $dep.name
                                Reqs = @()
                                Source = $dep.source
                                Kinds = @()
                                Users = @()
                            }
                        }
                        $table[$dep.name].Reqs += $dep.req
                        if ($dep.kind) { $table[$dep.name].Kinds += $dep.kind } else { $table[$dep.name].Kinds += 'normal' }
                        $table[$dep.name].Users += $pkg.name
                    }
                }

                $result = @()
                foreach ($key in ($table.Keys | Sort-Object)) {
                    $entry = $table[$key]
                    $result += [pscustomobject]@{
                        Name = $entry.Name
                        Req = (($entry.Reqs | Sort-Object -Unique) -join ' | ')
                        Source = $entry.Source
                        Kind = (($entry.Kinds | Sort-Object -Unique) -join ',')
                        Users = (($entry.Users | Sort-Object -Unique) -join ',')
                    }
                }
                return $result
            } catch {
                # the metadata could not be read, the manifests are read below
            }
        }
    }

    return (Get-DirectDependenciesFromManifests $Root)
}

# The fields of one dependency of a manifest, the way cargo writes them.
function Get-DependencyFields {
    param($Value)

    $fields = @{}

    if ($Value -is [hashtable]) {
        foreach ($key in $Value.Keys) { $fields[$key] = [string]$Value[$key] }
        return $fields
    }

    $text = ([string]$Value).Trim()
    if (-not $text.StartsWith('{')) {
        $fields['version'] = $text.Trim('"')
        return $fields
    }

    foreach ($key in @('version', 'git', 'path', 'package', 'workspace')) {
        $m = [regex]::Match($text, ($key + '\s*=\s*(?:"([^"]*)"|true|false)'))
        if ($m.Success) {
            if ($m.Groups[1].Success) { $fields[$key] = $m.Groups[1].Value }
            else { $fields[$key] = $m.Value }
        }
    }

    return $fields
}

# The same list, read from the manifests of the workspace, for a machine
# where cargo cannot be run.
function Get-DirectDependenciesFromManifests {
    param([string]$Root)

    $rootManifest = Read-TomlFile (Join-Path $Root 'Cargo.toml')
    $workspace = @{}
    if ($null -ne $rootManifest) {
        # the table of the workspace is written as [workspace.dependencies]
        $wsTable = $null
        if ($rootManifest.ContainsKey('workspace.dependencies')) {
            $wsTable = $rootManifest['workspace.dependencies']
        }
        elseif ($rootManifest.ContainsKey('workspace') -and $rootManifest['workspace'].ContainsKey('dependencies')) {
            $wsTable = $rootManifest['workspace']['dependencies']
        }

        if ($null -ne $wsTable) {
            foreach ($key in $wsTable.Keys) { $workspace[$key] = $wsTable[$key] }
        }
    }

    $result = @()
    $seen = @{}

    foreach ($file in (Get-WorkspaceManifests $Root)) {
        $manifest = Read-TomlFile $file.FullName
        if ($null -eq $manifest) { continue }

        foreach ($key in $manifest.Keys) {
            $section = $manifest[$key]
            if ($section -is [System.Array]) { continue }
            if ($null -eq $section) { continue }
            if ($key -notmatch '(^|\.)(dev-|build-)?dependencies$') { continue }

            foreach ($depName in $section.Keys) {
                $name = $depName
                $req = ''
                $source = 'registry+https://github.com/rust-lang/crates.io-index'
                $isPath = $false
                $isGit = $false

                $fields = Get-DependencyFields $section[$depName]

                # A dependency that says workspace = true is written in the
                # table of the workspace, so that is the place it is read.
                if ($fields.ContainsKey('workspace')) {
                    if (-not $workspace.ContainsKey($depName)) { continue }
                    $fields = Get-DependencyFields $workspace[$depName]
                }

                if ($fields.ContainsKey('package')) { $name = $fields['package'] }
                if ($fields.ContainsKey('version')) { $req = $fields['version'] }
                if ($fields.ContainsKey('git')) { $isGit = $true; $source = 'git+' + $fields['git'] }
                if ($fields.ContainsKey('path')) { $isPath = $true }

                # A path dependency stays inside the workspace, so it is not
                # a package of the outside world.
                if ($isPath) { continue }

                if ($req -eq '') { $req = '*' }

                $key2 = $name + '|' + $source
                if ($seen.ContainsKey($key2)) { continue }
                $seen[$key2] = $true

                $result += [pscustomobject]@{
                    Name = $name
                    Req = $req
                    Source = $source
                    Kind = 'normal'
                    Users = $file.BaseName
                }
            }
        }
    }

    return @($result | Sort-Object Name)
}

# ----------------------------------------------------------------- the run ---

Write-Report 'CodeWeaver 第三方依赖与许可证检查'
Write-Report ('仓库：' + $root)

if (-not (Test-Path -LiteralPath $PolicyPath)) {
    Write-Report ('找不到策略文件：' + $PolicyPath)
    exit 1
}

$policy = Read-TomlFile $PolicyPath
if ($null -eq $policy) {
    Write-Report ('策略文件读不出来：' + $PolicyPath)
    exit 1
}

$allow = @(Get-TomlList $policy['policy'] 'allow')
$review = @(Get-TomlList $policy['policy'] 'review')
$deny = @(Get-TomlList $policy['policy'] 'deny')
$exceptions = @(Get-TomlList $policy['policy'] 'exceptions')
$allowedSources = @(Get-TomlList $policy['sources'] 'allowed')
$reviewSources = @(Get-TomlList $policy['sources'] 'review')
$firstPartyPrefixes = @(Get-TomlList $policy['first_party'] 'name_prefixes')
$firstPartyNames = @(Get-TomlList $policy['first_party'] 'names')

# The packages the policy settles on its own, so the license of the source
# does not have to be the answer.
$exceptionByName = @{}
foreach ($exception in @(Get-TomlList $policy 'exception')) {
    $name = [string]$exception['name']
    if ($name -eq '') { continue }
    $exceptionByName[$name] = $exception
}

if ($allowedSources.Count -eq 0) { $allowedSources = @('crates.io') }
if ($reviewSources.Count -eq 0) { $reviewSources = @('git') }

$lockPath = Join-Path $root 'Cargo.lock'
if (-not (Test-Path -LiteralPath $lockPath)) {
    Write-Report ('找不到 Cargo.lock：' + $lockPath)
    exit 1
}

$lockPackages = @(Read-CargoLock $lockPath)
if ($lockPackages.Count -eq 0) {
    Write-Report 'Cargo.lock 里没有包，检查读不出东西'
    exit 1
}

$registryDirs = @(Get-RegistryDirs)
$gitDirs = @(Get-GitCheckoutDirs)

Write-Report ('registry 目录：' + $(if ($registryDirs.Count -eq 0) { '（没有）' } else { (($registryDirs | ForEach-Object { $_.Name }) -join ', ') }))
Write-Report ('Cargo.lock 里的包：' + $lockPackages.Count)

# The license of every package of the lock file, and where it came from.
$licenses = @{}
$notFetched = @()
$unknownLicense = @()

foreach ($pkg in $lockPackages) {
    if ($pkg.Source -eq '') { continue }

    $directory = Find-PackageDirectory -Name $pkg.Name -Version $pkg.Version -Source $pkg.Source -RegistryDirs $registryDirs -GitDirs $gitDirs
    if ($null -eq $directory) {
        $notFetched += ($pkg.Name + ' ' + $pkg.Version)
        continue
    }

    $license = Get-ManifestLicense $directory
    if ([string]::IsNullOrWhiteSpace($license)) {
        $licenseFile = Get-ManifestLicenseFile $directory
        $unknownLicense += ($pkg.Name + ' ' + $pkg.Version + $(if ($licenseFile) { '（只有 license-file：' + $licenseFile + '）' } else { '（没有 license 字段）' }))
        $license = ''
    }

    $licenses[$pkg.Name + ' ' + $pkg.Version] = $license
}

# The packages the workspace depends on directly.
$directDeps = @(Get-DirectDependencies $Root)
Write-Report ('直接依赖：' + $directDeps.Count)

# The packages of the repository that are not part of the product itself.
$workspaceManifests = Get-WorkspaceManifests $Root
$localManifests = @{}
foreach ($file in $workspaceManifests) {
    $manifest = Read-TomlFile $file.FullName
    if ($null -eq $manifest) { continue }
    $name = ''
    foreach ($key in $manifest.Keys) {
        if ($key -eq 'package') {
            $section = $manifest[$key]
            if ($section.ContainsKey('name')) { $name = [string]$section['name'] }
        }
    }
    if ($name -ne '') {
        $relative = $file.Directory.FullName.Substring($root.Length + 1).Replace('\', '/')
        $localManifests[$name] = $relative
    }
}

function Test-FirstParty {
    param([string]$Name)
    if ($firstPartyNames -contains $Name) { return $true }
    foreach ($prefix in $firstPartyPrefixes) {
        if ($prefix -ne '' -and $Name.StartsWith($prefix)) { return $true }
    }
    return $false
}

# The packages that live in this repository but come from another project.
$vendored = @()
foreach ($pkg in $lockPackages) {
    if ($pkg.Source -ne '') { continue }
    if (Test-FirstParty $pkg.Name) { continue }
    $vendored += $pkg
}

# The manifest that is wanted: the direct dependencies and the packages of
# another project that live in this repository.
$expected = @()
$directNames = @{}

foreach ($dep in $directDeps) {
    $candidates = @($lockPackages | Where-Object { $_.Name -eq $dep.Name -and $_.Source -ne '' })
    $chosen = $null
    foreach ($candidate in $candidates) {
        if ($null -ne $chosen) { continue }
        if (Test-SemverSatisfies -Version $candidate.Version -Requirement $dep.Req) { $chosen = $candidate }
    }
    if ($null -eq $chosen -and $candidates.Count -gt 0) { $chosen = $candidates[0] }

    $version = ''
    $license = ''
    $source = Get-SourceKind $dep.Source
    if ($null -ne $chosen) {
        $version = $chosen.Version
        $license = $licenses[$chosen.Name + ' ' + $chosen.Version]
        if ($null -eq $license) { $license = '' }
        $source = Get-SourceKind $chosen.Source
    }

    $directNames[$dep.Name] = $true
    $expected += [pscustomobject]@{
        Name = $dep.Name
        Version = $version
        License = $license
        Source = $source
        Path = ''
    }
}

foreach ($pkg in $vendored) {
    $license = ''
    $relative = ''
    if ($localManifests.ContainsKey($pkg.Name)) {
        $relative = $localManifests[$pkg.Name]
        $directory = Join-Path $root $relative
        $license = Get-ManifestLicense $directory
        if ([string]::IsNullOrWhiteSpace($license)) {
            $license = ''
            $unknownLicense += ($pkg.Name + ' ' + $pkg.Version + '（仓库里的包没有 license 字段）')
        }
    }

    $expected += [pscustomobject]@{
        Name = $pkg.Name
        Version = $pkg.Version
        License = $license
        Source = 'path'
        Path = $relative
    }
}

$expected = @($expected | Sort-Object Name)

if ($Update) {
    $lines = New-Object System.Collections.Generic.List[string]
    $lines.Add('# The third party packages of the editor.')
    $lines.Add('#')
    $lines.Add('# Every package here is a package the editor depends on directly, or a')
    $lines.Add('# package that lives in this repository but comes from another project.')
    $lines.Add('# The packages that come in through another package are covered by the')
    $lines.Add('# rule in the policy file.')
    $lines.Add('#')
    $lines.Add('# This file is written by tools\license-check.ps1 -Update.')
    $lines.Add('')
    $lines.Add('[manifest]')
    $lines.Add('schema = 1')
    $lines.Add('product = "CodeWeaver"')
    $lines.Add('policy = "third_party/license-policy.toml"')
    $lines.Add('')

    foreach ($entry in $expected) {
        $lines.Add('[[package]]')
        $lines.Add('name = "' + $entry.Name + '"')
        $lines.Add('version = "' + $entry.Version + '"')
        $lines.Add('license = "' + $entry.License + '"')
        $lines.Add('source = "' + $entry.Source + '"')
        if ($entry.Path -ne '') { $lines.Add('path = "' + $entry.Path + '"') }
        $lines.Add('')
    }

    $directory = Split-Path -Parent $ManifestPath
    if (-not (Test-Path -LiteralPath $directory)) {
        New-Item -ItemType Directory -Path $directory -Force | Out-Null
    }
    [System.IO.File]::WriteAllText($ManifestPath, (($lines -join "`n") + "`n"), (New-Object System.Text.UTF8Encoding($false)))
    Write-Report ('清单已经重写：' + $ManifestPath)
}

# ------------------------------------------------------ the completeness ----

$manifest = Read-TomlFile $ManifestPath
if ($null -eq $manifest) {
    Write-Report ('清单读不出来：' + $ManifestPath)
    exit 1
}

$manifestEntries = @(Get-TomlList $manifest 'package')

$expectedByName = @{}
foreach ($entry in $expected) { $expectedByName[$entry.Name] = $entry }

$manifestByName = @{}
foreach ($entry in $manifestEntries) {
    $name = [string]$entry['name']
    if ($name -eq '') { continue }
    if ($manifestByName.ContainsKey($name)) {
        Add-Problem ('清单里 ' + $name + ' 写了两遍')
        continue
    }
    $manifestByName[$name] = $entry
}

foreach ($name in ($expectedByName.Keys | Sort-Object)) {
    $entry = $expectedByName[$name]
    if (-not $manifestByName.ContainsKey($name)) {
        Add-Problem ('清单里少了 ' + $name + ' ' + $entry.Version + '（' + $entry.Source + '）')
        continue
    }

    $found = $manifestByName[$name]
    $foundVersion = [string]$found['version']
    $foundLicense = [string]$found['license']
    $foundSource = [string]$found['source']

    if ($entry.Version -ne '' -and $foundVersion -ne $entry.Version) {
        Add-Problem ($name + ' 的版本对不上：清单写 ' + $foundVersion + '，Cargo.lock 里是 ' + $entry.Version)
    }
    if ($entry.License -ne '' -and $foundLicense -ne $entry.License) {
        Add-Problem ($name + ' 的许可证对不上：清单写 ' + $foundLicense + '，源码里是 ' + $entry.License)
    }
    if ($foundSource -ne $entry.Source) {
        Add-Problem ($name + ' 的来源对不上：清单写 ' + $foundSource + '，实际是 ' + $entry.Source)
    }
}

foreach ($name in ($manifestByName.Keys | Sort-Object)) {
    if (-not $expectedByName.ContainsKey($name)) {
        Add-Problem ('清单里多了 ' + $name + '，工作区里没有这个依赖')
    }
}

# ---------------------------------------------------- the license judgment ---

$countAllow = 0
$countReview = 0
$countDeny = 0
$countUnknown = 0
$sourceCrates = 0
$sourceGit = 0
$sourceOther = 0

Write-Report ''
Write-Report '== 每个包的结论 =='

foreach ($pkg in $lockPackages) {
    if ($pkg.Source -eq '') { continue }

    $kind = Get-SourceKind $pkg.Source
    if ($kind -eq 'crates.io') { $sourceCrates = $sourceCrates + 1 }
    elseif ($kind -like 'git*') { $sourceGit = $sourceGit + 1 }
    else { $sourceOther = $sourceOther + 1 }

    $key = $pkg.Name + ' ' + $pkg.Version
    if (-not $licenses.ContainsKey($key)) {
        Write-Report ('[未下载] ' + $kind + ' ' + $pkg.Name + ' ' + $pkg.Version + ' 源码不在本机')
        continue
    }

    $license = $licenses[$key]
    $exceptionNote = ''
    if ($exceptionByName.ContainsKey($pkg.Name)) {
        $exception = $exceptionByName[$pkg.Name]
        $exceptionLicense = [string]$exception['license']
        if ($exceptionLicense -ne '') { $license = $exceptionLicense }
        $reason = [string]$exception['reason']
        if ($reason -eq '') { $reason = '策略文件里写着的例外' }
        $exceptionNote = '  <- 策略文件里的例外：' + $reason
    }

    $decision = Get-LicenseDecision -Expression $license -Allow $allow -Review $review -Deny $deny -Exceptions $exceptions

    $note = $exceptionNote
    if ($decision.Decision -eq 'ALLOW' -and $note -eq '') {
        foreach ($id in $decision.Mentions) {
            if ($review -contains $id) { $note = '  <- 表达式里还有 ' + $id; break }
        }
    }

    Write-Report ('[' + $decision.Decision + '] ' + $kind + ' ' + $pkg.Name + ' ' + $pkg.Version + '  ' + $license + $note)

    if ($decision.Decision -eq 'ALLOW') { $countAllow = $countAllow + 1 }
    elseif ($decision.Decision -eq 'REVIEW') { $countReview = $countReview + 1; Add-Review ($pkg.Name + ' ' + $pkg.Version + '  ' + $license) }
    elseif ($decision.Decision -eq 'DENY') { $countDeny = $countDeny + 1; Add-Problem ($pkg.Name + ' ' + $pkg.Version + ' 用了不许用的许可证：' + $license) }
    else { $countUnknown = $countUnknown + 1; Add-Problem ($pkg.Name + ' ' + $pkg.Version + ' 的许可证判不了：' + $license) }

    # The source has to be one the policy knows. A package that does not
    # come from crates.io is written down in the manifest and a person has
    # to look at it.
    $sourceClass = $kind
    if ($kind -like 'git+*') { $sourceClass = 'git' }

    if ($sourceClass -eq 'crates.io') {
        if ($allowedSources -notcontains $sourceClass) {
            Add-Problem ($pkg.Name + ' ' + $pkg.Version + ' 来自不放行的源：' + $kind)
        }
    }
    elseif ($reviewSources -contains $sourceClass) {
        Add-Review ($pkg.Name + ' ' + $pkg.Version + ' 来自 ' + $kind + '，不是 crates.io')
    }
    elseif ($allowedSources -contains $sourceClass) {
        # the source is allowed
    }
    else {
        Add-Problem ($pkg.Name + ' ' + $pkg.Version + ' 来自没人认过的源：' + $kind)
    }
}

Write-Report ''
Write-Report '== 仓库里的第三方代码 =='

foreach ($pkg in $vendored) {
    $key = $pkg.Name + ' ' + $pkg.Version
    $license = ''
    $entry = $expectedByName[$pkg.Name]
    if ($null -ne $entry) { $license = $entry.License }

    if ($license -eq '') {
        Write-Report ('[UNKNOWN] path ' + $pkg.Name + ' ' + $pkg.Version + '  没有许可证')
        $countUnknown = $countUnknown + 1
        Add-Problem ($pkg.Name + ' ' + $pkg.Version + ' 在仓库里，没有许可证')
        continue
    }

    $decision = Get-LicenseDecision -Expression $license -Allow $allow -Review $review -Deny $deny -Exceptions $exceptions
    Write-Report ('[' + $decision.Decision + '] path ' + $pkg.Name + ' ' + $pkg.Version + '  ' + $license)

    if ($decision.Decision -eq 'ALLOW') { $countAllow = $countAllow + 1 }
    elseif ($decision.Decision -eq 'REVIEW') { $countReview = $countReview + 1; Add-Review ($pkg.Name + ' ' + $pkg.Version + '  ' + $license) }
    elseif ($decision.Decision -eq 'DENY') { $countDeny = $countDeny + 1; Add-Problem ($pkg.Name + ' ' + $pkg.Version + ' 用了不许用的许可证：' + $license) }
    else { $countUnknown = $countUnknown + 1; Add-Problem ($pkg.Name + ' ' + $pkg.Version + ' 的许可证判不了：' + $license) }
}

# --------------------------------------------------------------- the report --

Write-Report ''
Write-Report '== 需要人确认 =='
if ($reviews.Count -eq 0) {
    Write-Report '（没有）'
} else {
    foreach ($line in $reviews) { Write-Report ('  ' + $line) }
}

Write-Report ''
Write-Report '== 问题 =='
if ($problems.Count -eq 0) {
    Write-Report '（没有）'
} else {
    foreach ($line in $problems) { Write-Report ('  ' + $line) }
}

if ($notFetched.Count -gt 0) {
    Write-Report ''
    Write-Report '== 本机没有下载的包 =='
    Write-Report ('  共 ' + $notFetched.Count + ' 个，先跑 cargo fetch 再跑一次检查')
    foreach ($line in ($notFetched | Select-Object -First 20)) { Write-Report ('  ' + $line) }
    if ($notFetched.Count -gt 20) { Write-Report ('  ... 还有 ' + ($notFetched.Count - 20) + ' 个') }
}

if ($unknownLicense.Count -gt 0) {
    Write-Report ''
    Write-Report '== 找不到许可证的包 =='
    foreach ($line in $unknownLicense) { Write-Report ('  ' + $line) }
}

Write-Report ''
Write-Report '== 总结 =='
Write-Report ('  直接依赖：' + $directDeps.Count + '，传递依赖：' + ($lockPackages.Count - $directDeps.Count - $vendored.Count) + '，仓库里的第三方：' + $vendored.Count)
Write-Report ('  许可证：放行 ' + $countAllow + '，要看一眼 ' + $countReview + '，不许用 ' + $countDeny + '，判不了 ' + $countUnknown)
Write-Report ('  来源：crates.io ' + $sourceCrates + '，git ' + $sourceGit + '，别的 ' + $sourceOther + '，仓库里 ' + $vendored.Count)
Write-Report ('  清单问题：' + $problems.Count + '，本机缺源码：' + $notFetched.Count)

$exitCode = 0
if ($problems.Count -gt 0) {
    $exitCode = 1
    Write-Report '  结果：失败'
} elseif ($notFetched.Count -gt 0 -or $unknownLicense.Count -gt 0) {
    $exitCode = 2
    Write-Report '  结果：本机无法验证'
} else {
    Write-Report '  结果：通过'
}

if ($ReportPath) {
    $directory = Split-Path -Parent $ReportPath
    if ($directory -and -not (Test-Path -LiteralPath $directory)) {
        New-Item -ItemType Directory -Path $directory -Force | Out-Null
    }
    [System.IO.File]::WriteAllText($ReportPath, (($report -join "`n") + "`n"), (New-Object System.Text.UTF8Encoding($false)))
    Write-Report ('  报告写到了：' + $ReportPath)
}

exit $exitCode
