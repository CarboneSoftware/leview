# Says again and again how loud the sound is that some processes give to Windows, until it is ended. It changes
# nothing, and it does not hear the sound: Windows only tells the highest level of each moment.
# sound-levels.ps1 <process>[,<process>...]
# Each line has the microseconds since 1970 and the level, from 0 to 1, or "none" if nothing is playing.
param([Parameter(Mandatory)][string]$Processes)

$ErrorActionPreference = 'Stop'
Add-Type @'
using System;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Threading;

[ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")]
class DeviceEnumerator { }

[ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("A95664D2-9614-4F35-A746-DE8DB63617E6")]
interface IDeviceEnumerator
{
    int EnumAudioEndpoints();
    [PreserveSig] int GetDefaultAudioEndpoint(int flow, int role, out IDevice device);
}

[ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("D666063F-1587-4E43-81F1-B948E807363F")]
interface IDevice
{
    int Activate(ref Guid type, int context, IntPtr options, [MarshalAs(UnmanagedType.IUnknown)] out object found);
}

[ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("77AA99A0-1BD6-484F-8BC7-2C654C9A9B6F")]
interface ISessionManager
{
    int GetAudioSessionControl();
    int GetSimpleAudioVolume();
    int GetSessionEnumerator(out ISessions sessions);
}

[ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("E2F5BB11-0570-40CA-ACDD-3AA01277DEE8")]
interface ISessions
{
    int GetCount(out int count);
    int GetSession(int index, [MarshalAs(UnmanagedType.IUnknown)] out object session);
}

[ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("bfb7ff88-7239-4fc9-8fa2-07c950be9c6d")]
interface ISession
{
    [PreserveSig] int GetState(out int state);
    int GetDisplayName();
    int SetDisplayName();
    int GetIconPath();
    int SetIconPath();
    int GetGroupingParam();
    int SetGroupingParam();
    int RegisterNotification();
    int UnregisterNotification();
    int GetSessionIdentifier();
    int GetSessionInstanceIdentifier();
    [PreserveSig] int GetProcessId(out uint process);
}

[ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("C02216F6-8C67-4B5B-9D00-D008E73E0064")]
interface IMeter
{
    [PreserveSig] int GetPeakValue(out float peak);
}

public static class Sound
{
    public static void Watch(uint[] processes)
    {
        const int Active = 1;
        IDevice device;
        if (((IDeviceEnumerator)new DeviceEnumerator()).GetDefaultAudioEndpoint(0, 1, out device) != 0)
        {
            Console.Out.WriteLine("this computer has no sound device");
            return;
        }
        var type = typeof(ISessionManager).GUID;
        object manager;
        device.Activate(ref type, 23, IntPtr.Zero, out manager);
        while (true)
        {
            ISessions sessions;
            ((ISessionManager)manager).GetSessionEnumerator(out sessions);
            int count;
            sessions.GetCount(out count);
            float? loudest = null;
            for (var index = 0; index < count; index++)
            {
                object session;
                sessions.GetSession(index, out session);
                uint process;
                int state;
                float peak;
                ((ISession)session).GetProcessId(out process);
                if (Array.IndexOf(processes, process) >= 0
                    && ((ISession)session).GetState(out state) == 0 && state == Active
                    && ((IMeter)session).GetPeakValue(out peak) == 0)
                {
                    loudest = Math.Max(loudest ?? 0, peak);
                }
                Marshal.ReleaseComObject(session);
            }
            Marshal.ReleaseComObject(sessions);
            var time = (DateTime.UtcNow - new DateTime(1970, 1, 1)).Ticks / 10;
            var level = loudest.HasValue ? loudest.Value.ToString("R", CultureInfo.InvariantCulture) : "none";
            Console.Out.WriteLine(time + " " + level);
            Console.Out.Flush();
            Thread.Sleep(20);
        }
    }
}
'@
[Sound]::Watch([uint32[]]($Processes -split ','))
