@echo off
rem Place Me installer for Command Prompt users.
rem
rem A .ps1 cannot run directly in cmd.exe (PowerShell script execution
rem lives in powershell.exe), so this shim is the one-line entry point
rem for CMD: it hands off to powershell.exe with the same flags the
rem documented PowerShell one-liner uses, and forwards any extra args.
rem
rem   install.cmd [--no-start] [--no-open]
rem
rem Downloaded form (no checkout needed):
rem   powershell -NoProfile -ExecutionPolicy Bypass -Command "iwr -useb https://raw.githubusercontent.com/Santhosh595/place-me/main/install.ps1 | iex"
powershell.exe -NoProfile -ExecutionPolicy Bypass -NoLogo -Command "& ([scriptblock]::Create((Invoke-WebRequest -UseBasicParsing 'https://raw.githubusercontent.com/Santhosh595/place-me/main/install.ps1').Content)) %*"
