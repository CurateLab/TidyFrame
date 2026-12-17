@echo off
rem Enables the Git hooks from .githooks (new branches only with two levels, as xxx/yyy). Run once per clone.
cd /d "%~dp0.."
git config core.hooksPath .githooks || (echo Git not found. & pause & exit /b 1)
echo Git hooks active: new branches must use two levels, e.g. fix/garmin-tokens or %USERNAME%/hr-zones.
echo Rules: .githooks\branch-rules.json
pause
