<#
.SYNOPSIS
    Скрипт сборки SonicFlame Player (EXE + Инсталлятор)
.DESCRIPTION
    Собирает готовый исполняемый файл и инсталлятор NSIS для Windows.
.PARAMETER Mode
    Режим сборки: 'all', 'exe', 'installer' (или без параметров для интерактивного меню)
#>

param(
    [ValidateSet("all", "exe", "installer")]
    [string]$Mode
)

$ErrorActionPreference = "Stop"
$ScriptDir = Split-Path -Parent $MyInvocation.MyCommand.Definition
Set-Location $ScriptDir

if ($Mode) {
    & node "scripts/build.mjs" "--$Mode"
} else {
    & node "scripts/build.mjs"
}
