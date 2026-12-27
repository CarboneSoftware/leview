# Presses an arrow, alone or with Shift, as the arrows of a keyboard do. Those of `uiautomation` are taken for the ones of the
# number pad, and with Num Lock on Windows lets go of Shift for them. It checks first that this process has the keyboard.
# keys.ps1 <process> <left, up, right or down> <times> [-Shift] [-Held]
# With -Held, it is held down until it has been said that many times.
param(
    [uint32]$Process,
    [ValidateSet('left', 'up', 'right', 'down')][string]$Key,
    [uint32]$Times,
    [switch]$Shift,
    [switch]$Held
)

$ErrorActionPreference = 'Stop'
Add-Type @'
using System;
using System.Runtime.InteropServices;

public static class Keys
{
    [DllImport("user32.dll")]
    static extern IntPtr GetForegroundWindow();

    [DllImport("user32.dll")]
    static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);

    [DllImport("user32.dll")]
    static extern uint MapVirtualKey(uint code, uint kind);

    [DllImport("user32.dll")]
    static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);

    public static bool IsOf(uint process)
    {
        uint owner;
        GetWindowThreadProcessId(GetForegroundWindow(), out owner);
        return owner == process;
    }

    public static void Send(byte key, bool isExtended, bool isUp)
    {
        uint flags = (isExtended ? 1u : 0u) | (isUp ? 2u : 0u);
        keybd_event(key, (byte)MapVirtualKey(key, 0), flags, UIntPtr.Zero);
    }
}
'@
$code = @{ left = 0x25; up = 0x26; right = 0x27; down = 0x28 }[$Key]
if (-not [Keys]::IsOf($Process)) { 'not in front'; exit 1 }
try {
    if ($Shift) { [Keys]::Send(0x10, $false, $false) }
    for ($time = 0; $time -lt $Times; $time++) {
        if (-not [Keys]::IsOf($Process)) { 'not in front'; exit 1 }
        [Keys]::Send($code, $true, $false)
        if (-not $Held) { [Keys]::Send($code, $true, $true) }
        Start-Sleep -Milliseconds 40
    }
} finally {
    if ($Held) { [Keys]::Send($code, $true, $true) }
    if ($Shift) { [Keys]::Send(0x10, $false, $true) }
}
'pressed'
