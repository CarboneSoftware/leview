# Says whether Windows shows the pointer now, and whether some program keeps the screen on. It changes nothing.
Add-Type @'
using System;
using System.Runtime.InteropServices;

public static class Desktop
{
    [StructLayout(LayoutKind.Sequential)]
    struct CursorInfo { public int Size; public int Flags; public IntPtr Cursor; public int X; public int Y; }

    [DllImport("user32.dll")]
    static extern bool GetCursorInfo(ref CursorInfo info);

    [DllImport("powrprof.dll")]
    static extern uint CallNtPowerInformation(int level, IntPtr input, int inputSize, out uint output, int outputSize);

    public static string State()
    {
        const int SystemExecutionState = 16;
        const uint DisplayRequired = 2;
        var info = new CursorInfo { Size = Marshal.SizeOf(typeof(CursorInfo)) };
        uint execution;
        if (!GetCursorInfo(ref info)) return "error pointer";
        if (CallNtPowerInformation(SystemExecutionState, IntPtr.Zero, 0, out execution, 4) != 0) return "error power";
        var shown = (info.Flags & 1) != 0 && info.Cursor != IntPtr.Zero;
        return (shown ? "shown" : "hidden") + " " + ((execution & DisplayRequired) != 0 ? "kept-on" : "free");
    }
}
'@
[Desktop]::State()
