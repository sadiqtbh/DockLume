# Dot-sourced by the release, installer and MSIX build scripts so every
# shipped binary is built the same way: no debug info, stripped symbols and no
# absolute build paths (source folder, cargo home, rustup toolchain, C++
# toolchain) in panic messages or anywhere else.
$releaseRoot = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $env:USERPROFILE '.rustup' }
# rustc applies the last matching prefix, so the broadest comes first and
# crate sources (cargo home\registry\src\<index>) end up as plain
# `crates\<name>-<version>\...`.
$remap = @(
    "--remap-path-prefix=$env:USERPROFILE=~",
    "--remap-path-prefix=$rustupHome=rustup",
    "--remap-path-prefix=$cargoHome=cargo",
    "--remap-path-prefix=$releaseRoot=docklume"
)
$registry = Join-Path $cargoHome 'registry\src'
if (Test-Path -LiteralPath $registry) {
    Get-ChildItem -LiteralPath $registry -Directory | ForEach-Object { $remap += "--remap-path-prefix=$($_.FullName)=crates" }
}
$git = Join-Path $cargoHome 'git\checkouts'
if (Test-Path -LiteralPath $git) { $remap += "--remap-path-prefix=$git=crates" }
$remap += '-Cdebuginfo=0', '-Cstrip=symbols'
# CARGO_ENCODED_RUSTFLAGS separates flags with 0x1F, so paths with spaces stay whole.
$env:CARGO_ENCODED_RUSTFLAGS = $remap -join [char]0x1F
Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
# The same for clang++ (island renderer): file names baked in by asserts or
# __FILE__ become relative.
$script:CppPrefixMaps = @("-ffile-prefix-map=$releaseRoot=docklume")
if ($env:DOCKLUME_CPP_COMPILER) {
    $cppToolchain = Split-Path -Parent (Split-Path -Parent $env:DOCKLUME_CPP_COMPILER)
    $script:CppPrefixMaps += "-ffile-prefix-map=$cppToolchain=llvm"
}
$script:CppPrefixMaps += "-ffile-prefix-map=$env:USERPROFILE=~"

# Fails the build if a payload file is source, a symbol file or a source map,
# or if a binary still names a build path.
# The Rust standard library ships prebuilt with its own CI paths
# (/rustc/<hash>/library/..., /cargo/registry/<hash>/...); those name no
# machine of ours and cannot be changed on the stable toolchain.
function Test-ReleasePayload([string[]]$Files) {
    $forbiddenNames = '\.(rs|ts|tsx|js\.map|map|cpp|h|cs|pdb|debug|toml|lock)$'
    $bad = @($Files | Where-Object { [IO.Path]::GetFileName($_) -match $forbiddenNames })
    if ($bad) { throw "Release payload contains source or debug files: $($bad -join ', ')" }
    $needles = @($releaseRoot, $cargoHome, $rustupHome, $env:USERPROFILE, 'sourceMappingURL', '.cargo\registry', '.cargo/registry') |
        Where-Object { $_ } | ForEach-Object { $_, ($_ -replace '\\', '/') } | Select-Object -Unique
    foreach ($file in $Files) {
        $bytes = [IO.File]::ReadAllBytes($file)
        $ascii = [Text.Encoding]::ASCII.GetString($bytes)
        $wide = [Text.Encoding]::Unicode.GetString($bytes)
        foreach ($needle in $needles) {
            if ($ascii.IndexOf($needle, [StringComparison]::OrdinalIgnoreCase) -ge 0 -or
                $wide.IndexOf($needle, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
                throw "$file still contains the build path or marker '$needle'"
            }
        }
    }
}
