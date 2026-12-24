@echo off
title Docklume - test notification
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0dev-test-notification.ps1" %*
