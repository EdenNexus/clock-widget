# Lists paired Bluetooth devices (connected or not, with battery % if Windows reports it) and
# USB drives (with free space) as one JSON line. Read-only. Used by clock.py's "Devices" card.
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$ErrorActionPreference = 'SilentlyContinue'
$bt = @{}
Get-PnpDevice -PresentOnly | Where-Object { $_.InstanceId -match '^BTHENUM\\DEV_|^BTHLE\\DEV_' } | ForEach-Object {
    $id = $_.InstanceId; $n = $_.FriendlyName
    $c = (Get-PnpDeviceProperty -InstanceId $id -KeyName '{83DA6326-97A6-4088-9453-A1923F573B29} 15').Data      # IsConnected
    $b = (Get-PnpDeviceProperty -InstanceId $id -KeyName '{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2').Data      # battery %
    if (-not $bt.ContainsKey($n)) { $bt[$n] = @{ name = $n; connected = $false; battery = $null } }
    if ($c -eq $true) { $bt[$n].connected = $true }
    if ($b -ne $null) { $bt[$n].battery = [int]$b }
}
$usb = @(Get-CimInstance Win32_LogicalDisk -Filter "DriveType=2" | ForEach-Object {
    @{ name = ("$($_.DeviceID) $($_.VolumeName)").Trim(); free = [int64]$_.FreeSpace; size = [int64]$_.Size } })
@{ bt = @($bt.Values); usb = $usb } | ConvertTo-Json -Compress -Depth 4
