# Turns the wheel where the pointer is, notch by notch. Before each one it checks that what is under the
# pointer is a window of this process, so that nothing of the user moves.
# wheel.ps1 <process> <notches> <away or towards the user>
param([uint32]$Process, [uint32]$Notches, [ValidateSet('away', 'towards')][string]$Direction)

$ErrorActionPreference = 'Stop'
Add-Type @'
using System;
using System.Runtime.InteropServices;

public static class Wheel
{
    [StructLayout(LayoutKind.Sequential)]
    struct Place { public int X; public int Y; }

    [DllImport("user32.dll")]
    static extern bool SetProcessDPIAware();

    [DllImport("user32.dll")]
    static extern bool GetCursorPos(out Place place);

    [DllImport("user32.dll")]
    static extern IntPtr WindowFromPoint(Place place);

    [DllImport("user32.dll")]
    static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);

    [DllImport("user32.dll")]
    static extern void mouse_event(uint flags, uint x, uint y, int data, UIntPtr extra);

    public static void Prepare() { SetProcessDPIAware(); }

    public static bool Turn(uint process, int notch)
    {
        Place place;
        uint owner;
        if (!GetCursorPos(out place)) return false;
        GetWindowThreadProcessId(WindowFromPoint(place), out owner);
        if (owner != process) return false;
        mouse_event(0x0800, 0, 0, notch * 120, UIntPtr.Zero);
        return true;
    }
}
'@
[Wheel]::Prepare()
$notch = if ($Direction -eq 'away') { 1 } else { -1 }
for ($turn = 0; $turn -lt $Notches; $turn++) {
    if (-not [Wheel]::Turn($Process, $notch)) { 'covered'; exit 1 }
    Start-Sleep -Milliseconds 30
}
'turned'
