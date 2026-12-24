param([string]$Compiler=$env:DOCKLUME_CPP_COMPILER,[string[]]$PrefixMaps=@())
$ErrorActionPreference='Stop'
if(!$Compiler){throw 'Set DOCKLUME_CPP_COMPILER to clang++.exe from LLVM/MinGW with C++/WinRT headers in include/winrt.'}
$root=Split-Path -Parent $PSScriptRoot
& $Compiler -std=c++23 -target x86_64-w64-mingw32 -DUNICODE -D_UNICODE -DWINVER=0x0A00 -D_WIN32_WINNT=0x0A00 -DNTDDI_VERSION=0x0A000008 -O1 -g0 @PrefixMaps -c (Join-Path $root 'apps/island/island.cpp') -o (Join-Path $root 'target/island.o')
if($LASTEXITCODE){throw 'Island renderer compilation failed'}
# The Docklume logo as the EXE's icon: llvm-windres next to clang++, else windres on PATH.
$windres=Join-Path (Split-Path -Parent $Compiler) 'llvm-windres.exe'
if(!(Test-Path -LiteralPath $windres)){$windres=(Get-Command windres -ErrorAction Stop).Source}
& $windres --target=pe-x86-64 -O coff --include-dir (Join-Path $root 'assets/brand') (Join-Path $root 'apps/island/island.rc') -o (Join-Path $root 'target/island-res.o')
if($LASTEXITCODE){throw 'Island icon resource failed'}
& $Compiler -std=c++23 -target x86_64-w64-mingw32 -DUNICODE -D_UNICODE -D_WIN32_WINNT=0x0A00 -DWINVER=0x0A00 -O1 -g0 -s @PrefixMaps -municode -mwindows -static (Join-Path $root 'apps/island/main.cpp') (Join-Path $root 'target/island.o') (Join-Path $root 'target/island-res.o') -o (Join-Path $root 'target/release/docklume-island.exe') -lole32 -loleaut32 -lshcore -ld2d1 -ldwrite -ldwmapi -lgdi32 -luser32 -lshell32 -lruntimeobject -lwindowscodecs -lsetupapi -lwinhttp -lpdh -liphlpapi -lwinmm -ldxva2 -lmsimg32
if($LASTEXITCODE){throw 'Native island build failed'}
