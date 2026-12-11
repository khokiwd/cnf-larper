# Installs ReShade (with add-on support) and DLSS 5 next to bin\larp.exe, and optionally a ReShade
# preset and its shaders from addresses you give. Started by reshade.cmd.
#
#   reshade.cmd                                  ReShade + the DLSS 5 files in bin\dlss-5-files
#   reshade.cmd -PresetUrl <url>                 also a preset (a .ini file) from that address
#   reshade.cmd -ShadersUrl <url>                also a shader pack (a .zip) from that address
#   reshade.cmd -ReShadeSetup <file>             use a ReShade_Setup_6.8.0_Addon.exe you already have
#   reshade.cmd -Uninstall                       takes back what this script put in
#
# ReShade: the official add-on installer of reshade.me, version 6.8.0, kept only if its SHA-256 is
# the one below; its 64-bit DLL is taken out of it (the installer is never run) and put in as
# bin\dxgi.dll. An earlier bin\dxgi.dll is kept as dxgi.dll.larp-backup.
#
# DLSS 5: nothing is downloaded. Make the folder bin\dlss-5-files yourself and put the files in it:
# nvngx_dlssnr.dll (NVIDIA's; it must carry NVIDIA's signature, or it is not used) and the ReShade
# add-on(s) for it (*.addon64). They are copied to bin\. The add-on is a community build whose
# contents this script cannot vouch for: use files you trust.
#
# A preset and shaders come from the address you give, nothing else, and are not checked beyond
# their being what they say (an .ini, a .zip whose files stay inside reshade-shaders).
#
#   reshade.cmd -ReShadeOnly | -DlssOnly | -AntiPiss     one part, as the F1 menu's rows run them
#
# -AntiPiss: the preset of github.com/khokiwd/antiurinefilter and the shader packs it uses, each
# at a fixed commit: GShade-Shaders (Halation), qUINT (Lightroom), prod80's (PD80 colour) and
# SweetFX (LumaSharpen) with ReShade's own headers. A pack whose folder is there is kept as it is.
#
# Exit codes: 0 done, 2 nothing to install (DLSS 5's files are not in bin\dlss-5-files), 1 failed.
param(
    [string]$PresetUrl,
    [string]$ShadersUrl,
    [string]$ReShadeSetup,
    [switch]$ReShadeOnly,     # only ReShade (the F1 menu's ReShade installer)
    [switch]$DlssOnly,        # only DLSS 5, from bin\dlss-5-files
    [switch]$AntiPiss,        # the Anti Piss Filter preset, with the shader packs it needs
    [switch]$Uninstall
)
$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$bin = $PSScriptRoot
$list = Join-Path $bin 'reshade-installed.txt'
$dxgi = Join-Path $bin 'dxgi.dll'
$backup = Join-Path $bin 'dxgi.dll.larp-backup'

$setupUrl = 'https://reshade.me/downloads/ReShade_Setup_6.8.0_Addon.exe'
$setupSha = 'afe4c8f13048306307983b8b3d41d5bf00a86820440b0e57dea10950e1176445'
$dllName = 'ReShade64.dll'

function Test-Reshade([string]$Path) {
    (Test-Path $Path) -and ((Get-Item $Path).VersionInfo.ProductName -eq 'ReShade')
}

function Add-Installed([string]$Path) {
    $rel = $Path.Substring($bin.Length).TrimStart('\')
    if (-not (Test-Path $list) -or -not ((Get-Content $list) -contains $rel)) { Add-Content $list $rel }
}

# ---- uninstall ---------------------------------------------------------------------------------
if ($Uninstall) {
    if (Test-Path $list) {
        foreach ($rel in Get-Content $list) {
            $p = Join-Path $bin $rel
            if ($rel -and (Test-Path $p -PathType Leaf)) { Remove-Item $p -Force; Write-Host "removed $rel" }
        }
        Remove-Item $list -Force
    } else {
        Write-Host 'Nothing recorded by this script (reshade-installed.txt is not there).'
    }
    if (Test-Path $backup) {
        Move-Item $backup $dxgi -Force
        Write-Host 'put back the dxgi.dll that was there before'
    }
    Write-Host 'Done. Shader folders and ReShade.ini were left as they are.'
    return
}

$doReShade = -not $DlssOnly -and -not $AntiPiss
$doDlss = -not $ReShadeOnly -and -not $AntiPiss
$doUrls = -not $ReShadeOnly -and -not $DlssOnly

# ---- 1. ReShade ----------------------------------------------------------------------------------
if ($doReShade) {
Write-Host ''
Write-Host '1. ReShade 6.8.0 with add-on support'
$tmp = Join-Path ([IO.Path]::GetTempPath()) ('larp-reshade-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
    $setup = $ReShadeSetup
    if (-not $setup) {
        $setup = Join-Path $tmp 'setup.exe'
        Write-Host "   downloading $setupUrl"
        Invoke-WebRequest -Uri $setupUrl -OutFile $setup -UseBasicParsing
    }
    $got = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLower()
    if ($got -ne $setupSha) { throw "the ReShade installer's SHA-256 is ${got}, not the expected ${setupSha}: not used" }

    $bytes = [IO.File]::ReadAllBytes($setup)
    # The installer is a program with a zip appended, and a signature after it. The archive's end
    # record is found from the back; the archive's start is where its directory's offset counts
    # from, and its directory is read here (.NET's reader does not take the appended form).
    $end = -1
    for ($i = $bytes.Length - 22; $i -ge [Math]::Max(0, $bytes.Length - 70000); $i--) {
        if ($bytes[$i] -eq 0x50 -and $bytes[$i + 1] -eq 0x4B -and $bytes[$i + 2] -eq 5 -and $bytes[$i + 3] -eq 6) { $end = $i; break }
    }
    if ($end -lt 0) { throw 'no archive found in the ReShade installer' }
    $start = $end - [BitConverter]::ToUInt32($bytes, $end + 12) - [BitConverter]::ToUInt32($bytes, $end + 16)
    if ($start -lt 0) { throw 'the ReShade installer holds a damaged archive' }
    $count = [BitConverter]::ToUInt16($bytes, $end + 10)
    $at = $start + [BitConverter]::ToUInt32($bytes, $end + 16)
    $out = Join-Path $tmp $dllName
    $found = $false
    for ($n = 0; $n -lt $count; $n++) {
        if ([BitConverter]::ToUInt32($bytes, $at) -ne 0x02014B50) { throw 'the ReShade installer holds a damaged archive' }
        $method = [BitConverter]::ToUInt16($bytes, $at + 10)
        $packed = [BitConverter]::ToUInt32($bytes, $at + 20)
        $size = [BitConverter]::ToUInt32($bytes, $at + 24)
        $nameLen = [BitConverter]::ToUInt16($bytes, $at + 28)
        $extraLen = [BitConverter]::ToUInt16($bytes, $at + 30)
        $commentLen = [BitConverter]::ToUInt16($bytes, $at + 32)
        $local = $start + [BitConverter]::ToUInt32($bytes, $at + 42)
        $name = [Text.Encoding]::UTF8.GetString($bytes, $at + 46, $nameLen)
        $at += 46 + $nameLen + $extraLen + $commentLen
        if ($name -ne $dllName) { continue }
        $data = $local + 30 + [BitConverter]::ToUInt16($bytes, $local + 26) + [BitConverter]::ToUInt16($bytes, $local + 28)
        if ($method -eq 0) {
            $file = New-Object byte[] $size
            [Array]::Copy($bytes, $data, $file, 0, $size)
        } elseif ($method -eq 8) {
            $in = [IO.MemoryStream]::new($bytes, [int]$data, [int]$packed)
            $deflate = New-Object IO.Compression.DeflateStream($in, [IO.Compression.CompressionMode]::Decompress)
            $file = New-Object byte[] $size
            $read = 0
            while ($read -lt $size) {
                $got2 = $deflate.Read($file, $read, $size - $read)
                if ($got2 -le 0) { break }
                $read += $got2
            }
            if ($read -ne $size) { throw "$dllName in the ReShade installer is short" }
        } else { throw "an archive method of the ReShade installer is not known ($method)" }
        [IO.File]::WriteAllBytes($out, $file)
        $found = $true
        break
    }
    if (-not $found) { throw "$dllName is not in the ReShade installer" }
    if (-not (Test-Reshade $out)) { throw "$dllName is not ReShade's" }

    if ((Test-Path $dxgi) -and -not (Test-Path $backup)) {
        $same = (Get-FileHash $dxgi).Hash -eq (Get-FileHash $out).Hash
        if (-not $same) { Copy-Item $dxgi $backup; Write-Host '   the dxgi.dll that was there is kept as dxgi.dll.larp-backup' }
    }
    Copy-Item $out $dxgi -Force
    Add-Installed $dxgi
    Write-Host '   bin\dxgi.dll is ReShade 6.8.0 (add-on support)'
} finally {
    Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
}

$ini = Join-Path $bin 'ReShade.ini'
if (-not (Test-Path $ini)) {
    @(
        '[GENERAL]',
        'EffectSearchPaths=.\reshade-shaders\Shaders\**',
        'TextureSearchPaths=.\reshade-shaders\Textures\**',
        'PresetPath=.\ReShadePreset.ini',
        '',
        '[INPUT]',
        'KeyOverlay=36,0,0,0'
    ) | Set-Content $ini -Encoding ASCII
    Add-Installed $ini
    Write-Host '   wrote bin\ReShade.ini (Home opens ReShade in the game)'
}

}

# ---- 2. DLSS 5 ---------------------------------------------------------------------------------
$dlssMissing = $false
if ($doDlss) {
Write-Host ''
Write-Host '2. DLSS 5 from bin\dlss-5-files'
$files = Join-Path $bin 'dlss-5-files'
if (-not (Test-Path $files)) {
    Write-Host '   the folder bin\dlss-5-files is not there: make it, put nvngx_dlssnr.dll and the add-on'
    Write-Host '   (*.addon64) in it, and run this again. Skipped.'
    $dlssMissing = $true
} else {
    $model = Join-Path $files 'nvngx_dlssnr.dll'
    if (Test-Path $model) {
        $sig = Get-AuthenticodeSignature $model
        if ($sig.Status -eq 'Valid' -and $sig.SignerCertificate.Subject -match 'NVIDIA Corporation') {
            Copy-Item $model (Join-Path $bin 'nvngx_dlssnr.dll') -Force
            Add-Installed (Join-Path $bin 'nvngx_dlssnr.dll')
            Write-Host '   nvngx_dlssnr.dll: NVIDIA signature valid, copied'
            $gotModel = $true
        } else {
            Write-Host "   nvngx_dlssnr.dll is not signed by NVIDIA (status $($sig.Status)): NOT copied"
            $dlssMissing = $true
        }
    } else {
        Write-Host '   nvngx_dlssnr.dll is not in the folder'
        $dlssMissing = $true
    }
    $addons = @(Get-ChildItem $files -Filter '*.addon64' -File)
    foreach ($a in $addons) {
        Copy-Item $a.FullName (Join-Path $bin $a.Name) -Force
        Add-Installed (Join-Path $bin $a.Name)
        Write-Host "   $($a.Name) copied (unsigned community add-on: use only what you trust)"
    }
    if (-not $addons) { Write-Host '   no *.addon64 add-on in the folder'; $dlssMissing = $true }
}
}

# ---- the Anti Piss Filter preset and the shader packs it uses -------------------------------------
function Expand-Pack([string]$Zip, [string]$Name, [bool]$Textures) {
    $root = Join-Path $bin 'reshade-shaders'
    $rootFull = [IO.Path]::GetFullPath($root).TrimEnd('\') + '\'
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $arc = [IO.Compression.ZipFile]::OpenRead($Zip)
    $count = 0
    try {
        foreach ($e in $arc.Entries) {
            if (-not $e.Name) { continue }
            $parts = $e.FullName -split '/'
            if ($parts.Length -lt 3) { continue }
            $kind = $parts[1]
            if ($kind -ne 'Shaders' -and -not ($kind -eq 'Textures' -and $Textures)) { continue }
            $rel = ($parts[2..($parts.Length - 1)]) -join '\'
            $dest = [IO.Path]::GetFullPath((Join-Path $root (Join-Path $kind (Join-Path $Name $rel))))
            if (-not $dest.StartsWith($rootFull, [StringComparison]::OrdinalIgnoreCase)) { throw "an entry leaves the shader folder: $($e.FullName)" }
            New-Item -ItemType Directory -Path (Split-Path $dest) -Force | Out-Null
            [IO.Compression.ZipFileExtensions]::ExtractToFile($e, $dest, $true)
            $count++
        }
    } finally { $arc.Dispose() }
    return $count
}

if ($AntiPiss) {
    Write-Host ''
    Write-Host '3. Anti Piss Filter Shader (github.com/khokiwd/antiurinefilter)'
    $packs = @(
        @{ name = 'GShade-Shaders'; what = 'GShade-Shaders (Halation)';               url = 'https://github.com/Mortalitas/GShade-Shaders/archive/99abfa46d4b2ccd3810f7c09ccd776974eead9bc.zip'; textures = $true },
        @{ name = 'qUINT';          what = 'qUINT (Lightroom)';                        url = 'https://github.com/martymcmodding/qUINT/archive/98fed77b26669202027f575a6d8f590426c21ebd.zip';          textures = $true },
        @{ name = 'PD80';           what = 'prod80 (PD80 colour, used by the preset)'; url = 'https://github.com/prod80/prod80-ReShade-Repository/archive/1c2ed5b093b03c558bfa6aea45c2087052e99554.zip'; textures = $false },
        @{ name = 'SweetFX';        what = 'SweetFX (LumaSharpen)';                    url = 'https://github.com/CeeJayDK/SweetFX/archive/93ddf39b357f5da534ed6d34ba4ec8cc7dcfa361.zip';             textures = $false },
        @{ name = 'ReShade';        what = "ReShade's own shader headers";             url = 'https://github.com/crosire/reshade-shaders/archive/fd0022170615ce0d8162d219bff07232fa6dd84f.zip';       textures = $false }
    )
    foreach ($pack in $packs) {
        $dir = Join-Path $bin ('reshade-shaders\Shaders\' + $pack.name)
        if ((Test-Path $dir) -and (Get-ChildItem $dir -Recurse -File -ErrorAction SilentlyContinue | Select-Object -First 1)) {
            Write-Host "   $($pack.what): already in bin\reshade-shaders\Shaders\$($pack.name), kept"
            continue
        }
        $zipFile = Join-Path ([IO.Path]::GetTempPath()) ('larp-pack-' + [Guid]::NewGuid().ToString('N') + '.zip')
        try {
            Write-Host "   downloading $($pack.what)"
            Invoke-WebRequest -Uri $pack.url -OutFile $zipFile -UseBasicParsing
            $n = Expand-Pack $zipFile $pack.name $pack.textures
            Write-Host "   $n files into bin\reshade-shaders\Shaders\$($pack.name)"
        } finally { Remove-Item $zipFile -Force -ErrorAction SilentlyContinue }
    }
    $PresetUrl = 'https://raw.githubusercontent.com/khokiwd/antiurinefilter/main/ReShadePreset.ini'
}

# ---- 3. shaders and preset, from the addresses given ---------------------------------------------
if ($doUrls -and $ShadersUrl) {
    Write-Host ''
    Write-Host "3. shader pack from $ShadersUrl"
    $zipFile = Join-Path ([IO.Path]::GetTempPath()) ('larp-shaders-' + [Guid]::NewGuid().ToString('N') + '.zip')
    try {
        Invoke-WebRequest -Uri $ShadersUrl -OutFile $zipFile -UseBasicParsing
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $root = Join-Path $bin 'reshade-shaders'
        New-Item -ItemType Directory -Path $root -Force | Out-Null
        $rootFull = [IO.Path]::GetFullPath($root).TrimEnd('\') + '\'
        $arc = [IO.Compression.ZipFile]::OpenRead($zipFile)
        try {
            # A pack from GitHub has one top folder: drop it, keep Shaders\ and Textures\.
            $count = 0
            foreach ($e in $arc.Entries) {
                if (-not $e.Name) { continue }
                $parts = $e.FullName -split '/'
                $i = [Array]::FindIndex($parts, [Predicate[string]] { param($s) $s -eq 'Shaders' -or $s -eq 'Textures' })
                if ($i -lt 0) { continue }
                $dest = [IO.Path]::GetFullPath((Join-Path $root ($parts[$i..($parts.Length - 1)] -join '\')))
                if (-not $dest.StartsWith($rootFull, [StringComparison]::OrdinalIgnoreCase)) { throw "an entry leaves the shader folder: $($e.FullName)" }
                New-Item -ItemType Directory -Path (Split-Path $dest) -Force | Out-Null
                [IO.Compression.ZipFileExtensions]::ExtractToFile($e, $dest, $true)
                $count++
            }
        } finally { $arc.Dispose() }
        Write-Host "   $count files into bin\reshade-shaders"
    } finally { Remove-Item $zipFile -Force -ErrorAction SilentlyContinue }
}
if (($doUrls -or $AntiPiss) -and $PresetUrl) {
    Write-Host ''
    Write-Host "4. preset from $PresetUrl"
    $preset = Join-Path $bin 'ReShadePreset.ini'
    $new = Join-Path ([IO.Path]::GetTempPath()) ('larp-preset-' + [Guid]::NewGuid().ToString('N') + '.ini')
    try {
        Invoke-WebRequest -Uri $PresetUrl -OutFile $new -UseBasicParsing
        $head = (Get-Content $new -TotalCount 5) -join "`n"
        if ($head -notmatch '(?m)^(PreprocessorDefinitions|Techniques|TechniqueSorting)=|^\[') { throw 'that does not look like a ReShade preset (.ini)' }
        if (Test-Path $preset) { Copy-Item $preset "$preset.larp-backup" -Force; Write-Host '   the preset that was there is kept as ReShadePreset.ini.larp-backup' }
        Copy-Item $new $preset -Force
        Add-Installed $preset
        Write-Host '   bin\ReShadePreset.ini written'
    } finally { Remove-Item $new -Force -ErrorAction SilentlyContinue }
}

if ($DlssOnly -and $dlssMissing) { Write-Host ''; Write-Host 'DLSS 5 was not installed: its files are not all in bin\dlss-5-files.'; exit 2 }

Write-Host ''
Write-Host 'Done. Start the game; Home opens ReShade. Uninstall: reshade.cmd -Uninstall'
