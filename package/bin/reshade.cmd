@echo off
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0reshade.ps1" %*
pause
