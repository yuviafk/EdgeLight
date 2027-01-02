# Removes Edge light and its own folder, nothing else.
$to = Join-Path $env:LOCALAPPDATA 'Programs\EdgeLight'
Get-Process edgelight -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$to*" } | Stop-Process -Force
# Discord's window may be open unseen during a call.
& (Join-Path $to 'edgelight.exe') --put-right | Out-Null
Get-AppxPackage -Name EdgeLight | Remove-AppxPackage
Remove-Item (Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Edge light.lnk') -ErrorAction SilentlyContinue
Remove-Item 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\EdgeLight' -ErrorAction SilentlyContinue
Start-Sleep 1
Set-Location $env:TEMP
Remove-Item $to -Recurse -Force -ErrorAction SilentlyContinue
Write-Host 'Edge light is removed. You can turn Developer Mode off again if you turned it on for this.'
