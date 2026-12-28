# 스토어판 표시 이름을 언어별로 (한국어 윈도우 = 햄순이zip): tools/store/pri 의 글을 resources.pri 로 만든다
# 윈도우 SDK 의 makepri.exe 가 있는 PC 에서 직접 실행 (PowerShell 5.1 가능). 지정한 출력 폴더에만 쓰고 그 밖은 건드리지 않음
# 쓰는 법: powershell -ExecutionPolicy Bypass -File make-pri.ps1 -Out C:\temp\pri [-Name HamsooniZip]
# 다음: 만든 resources.pri 를 리눅스 쪽 폴더에 두고 HZ_STORE_PRI=<그 파일> 로 make-store-msix.py 실행
param(
    [Parameter(Mandatory = $true)][string]$Out,
    [string]$Name = 'HamsooniZip'
)
$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$src = Join-Path $here 'pri'
$kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
$makepri = Get-ChildItem -Path $kits -Recurse -Filter makepri.exe -ErrorAction SilentlyContinue |
    Where-Object { $_.FullName -match '\\x64\\' } | Sort-Object FullName -Descending | Select-Object -First 1
if (-not $makepri) { throw "makepri.exe 를 찾지 못했어요 (Windows SDK 필요): $kits" }
New-Item -ItemType Directory -Force -Path $Out | Out-Null
$pri = Join-Path $Out 'resources.pri'
& $makepri.FullName new /pr $src /cf (Join-Path $here 'priconfig.xml') /in $Name /of $pri /o
if ($LASTEXITCODE -ne 0) { throw "makepri 실패 ($LASTEXITCODE)" }
& $makepri.FullName dump /if $pri /of (Join-Path $Out 'resources.pri.xml') /o | Out-Null
Get-FileHash -Algorithm SHA256 $pri | Format-List
