@echo off
rem Put aether.exe next to this file, then double-click.
set /p OP=Operator name (e.g. irancell): 
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0test.ps1" -Bin "%~dp0aether.exe" -Name "%OP%"
pause
