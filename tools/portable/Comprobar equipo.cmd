@echo off
chcp 65001 >nul
title hw-overlay
cd /d "%~dp0"
echo Leyendo el hardware de este equipo. Tarda unos segundos y no cambia nada.
echo.
"%~dp0hwo.exe" report --no-logs --output "%~dp0informe.json"
echo.
pause
