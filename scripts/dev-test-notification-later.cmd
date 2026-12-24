@echo off
title Docklume - test notification in 8 seconds
powershell -NoProfile -ExecutionPolicy Bypass -WindowStyle Minimized -File "%~dp0dev-test-notification.ps1" -Delay 8 -Count 2
