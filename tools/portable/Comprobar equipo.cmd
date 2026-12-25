@echo off
chcp 65001 >nul
title Framelay
cd /d "%~dp0"
echo Leyendo el hardware de este equipo. Tarda unos segundos y no cambia nada.
echo.
"%~dp0framelay-cli.exe" report --no-logs --output "%~dp0informe.json"
echo.
pause
