# Compares Leview with Microsoft Photos: how long an image takes to be on screen, and the memory of each one.
# docs/benchmarks/README.md says how it measures and what it gave. From the root of the repository:
#
#   cargo xtask bench image    # makes the program and the image, and leaves the copy that is measured
#   powershell -ExecutionPolicy Bypass -File docs/benchmarks/photos.ps1
#
# It minimises every window, and opens and closes both programs for some minutes. Do not use the computer. It does not
# touch the Leview that is installed. It stops if Photos is open, because it closes it by force.
param(
    [int]$Runs = 10,
    # Where to leave a picture of each window, to check what was measured.
    [string]$Pictures = ''
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot\..\..").Path
$leview = Join-Path $root 'target\release\trial\leview.exe'
$photo = Join-Path $root 'target\fixtures\image\photo-12mp.jpg'
foreach ($file in $leview, $photo) {
    if (-not (Test-Path $file)) { throw "$file is missing: run cargo xtask bench image first" }
}
$package = Get-AppxPackage Microsoft.Windows.Photos
if (-not $package) { throw 'Microsoft Photos is not installed' }
# The kind of file with which Photos opens a JPEG.
$classes = 'Registry::HKEY_CLASSES_ROOT'
$kind = (Get-Item "$classes\.jpg\OpenWithProgids").Property | Where-Object {
    $of = Get-ItemProperty "$classes\$_\Application" -ErrorAction SilentlyContinue
    $of -and $of.AppUserModelID -eq "$($package.PackageFamilyName)!App"
} | Select-Object -First 1
if (-not $kind) { throw 'Photos does not say that it opens JPEG' }

Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public static class Eye {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    delegate bool Each(IntPtr window, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumWindows(Each each, IntPtr data);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out int process);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr window, int what, out Rect value, int size);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr window, int what, out int value, int size);

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct Order {
        public int Size, Mask; public IntPtr Window;
        public string Verb, File, Parameters, Directory;
        public int Show; public IntPtr Instance, List; public string Class;
        public IntPtr Key; public int HotKey; public IntPtr Icon, Process;
    }
    [DllImport("shell32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern bool ShellExecuteEx(ref Order order);

    // Without this, Windows says other sizes if the screen has a scale.
    static void Real() { SetThreadDpiAwarenessContext(new IntPtr(-4)); }

    // Opens a file as File Explorer does with the program of that kind of file, which may not be the default one.
    public static Action Packaged(string kind, string file) {
        return () => {
            // SEE_MASK_CLASSNAME, SEE_MASK_NOASYNC and SEE_MASK_FLAG_NO_UI.
            var order = new Order { Mask = 0x1 | 0x100 | 0x400, Verb = "open", File = file, Class = kind, Show = 1 };
            order.Size = Marshal.SizeOf(order);
            if (!ShellExecuteEx(ref order)) throw new System.ComponentModel.Win32Exception();
        };
    }

    // Starts Leview with a data folder that is not that of the user.
    public static Action Program(string program, string argument, string data) {
        var start = new ProcessStartInfo(program, "\"" + argument + "\"") { UseShellExecute = false };
        start.EnvironmentVariables["LEVIEW_DATA_DIR"] = data;
        return () => Process.Start(start).Dispose();
    }

    // The largest window of those processes that is on screen.
    public static IntPtr Window(int[] processes, out Rect place) {
        Real();
        var best = IntPtr.Zero; long most = 0; var where = new Rect();
        EnumWindows((window, data) => {
            int process, cloaked; Rect rect;
            GetWindowThreadProcessId(window, out process);
            if (Array.IndexOf(processes, process) < 0 || !IsWindowVisible(window)) return true;
            DwmGetWindowAttribute(window, 14, out cloaked, 4);
            if (cloaked != 0 || DwmGetWindowAttribute(window, 9, out rect, 16) != 0) return true;
            long area = (long)(rect.Right - rect.Left) * (rect.Bottom - rect.Top);
            if (area > most) { most = area; best = window; where = rect; }
            return true;
        }, IntPtr.Zero);
        place = where;
        return best;
    }
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint how);
    // Without moving it, nor changing what is over it.
    public static void Resize(IntPtr window, int width, int height) {
        Real();
        SetWindowPos(window, IntPtr.Zero, 0, 0, width, height, 0x2 | 0x4 | 0x10);
    }
    public static void Close(IntPtr window) { PostMessage(window, 0x10, IntPtr.Zero, IntPtr.Zero); }

    public static void Save(Rect r, string file) {
        Real();
        using (var picture = new Bitmap(r.Right - r.Left, r.Bottom - r.Top))
        using (var graphics = Graphics.FromImage(picture)) {
            graphics.CopyFromScreen(r.Left, r.Top, 0, 0, picture.Size);
            picture.Save(file, ImageFormat.Png);
        }
    }

    const int Cells = 4, Side = 24, Tolerance = 8;

    // The mean colour of each cell of a square in the middle of the window.
    static int[] Look(Graphics graphics, Bitmap picture, int left, int top) {
        graphics.CopyFromScreen(left, top, 0, 0, picture.Size);
        var bits = picture.LockBits(new Rectangle(Point.Empty, picture.Size), ImageLockMode.ReadOnly, PixelFormat.Format32bppRgb);
        var raw = new byte[bits.Stride * picture.Height];
        Marshal.Copy(bits.Scan0, raw, 0, raw.Length);
        picture.UnlockBits(bits);
        var sums = new int[Cells * Cells * 3];
        for (int y = 0; y < picture.Height; y++)
            for (int x = 0; x < picture.Width; x++)
                for (int c = 0; c < 3; c++)
                    sums[(y / Side * Cells + x / Side) * 3 + c] += raw[y * bits.Stride + x * 4 + c];
        for (int i = 0; i < sums.Length; i++) sums[i] /= Side * Side;
        return sums;
    }
    static bool Same(int[] one, int[] other) {
        for (int i = 0; i < one.Length; i++) if (Math.Abs(one[i] - other[i]) > Tolerance) return false;
        return true;
    }

    // Milliseconds from the order until the middle of the window has what it has at the end, and never changes again.
    // -1 if nothing changed. `step` is the longest time between two looks, which is how much it can be wrong.
    public static double Time(Action open, int x, int y, int patience, out double step) {
        Real();
        int size = Cells * Side;
        var seen = new List<KeyValuePair<double, int[]>>();
        using (var picture = new Bitmap(size, size, PixelFormat.Format32bppRgb))
        using (var graphics = Graphics.FromImage(picture)) {
            var before = Look(graphics, picture, x - size / 2, y - size / 2);
            var clock = Stopwatch.StartNew();
            // It is asked for in another thread, because it may not return until the window is there.
            Exception failure = null;
            var asking = new Thread(() => { try { open(); } catch (Exception error) { failure = error; } });
            asking.SetApartmentState(ApartmentState.STA);
            asking.Start();
            while (clock.ElapsedMilliseconds < patience) {
                var look = Look(graphics, picture, x - size / 2, y - size / 2);
                seen.Add(new KeyValuePair<double, int[]>(clock.Elapsed.TotalMilliseconds, look));
                Thread.Sleep(1);
            }
            asking.Join();
            if (failure != null) throw failure;
            var last = seen[seen.Count - 1].Value;
            step = 0;
            if (Same(before, last)) return -1;
            int first = seen.Count - 1;
            while (first > 0 && Same(seen[first - 1].Value, last)) first--;
            for (int i = 1; i <= first; i++) step = Math.Max(step, seen[i].Key - seen[i - 1].Key);
            return seen[first].Key;
        }
    }
}
'@

# The processes of a program and all those that they started.
function Get-Family([string]$folder) {
    $all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, ExecutablePath, CreationDate
    $found = @($all | Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith($folder, 'OrdinalIgnoreCase') })
    for ($i = 0; $i -lt $found.Count; $i++) {
        $parent = $found[$i]
        $found += @($all | Where-Object {
                $_.ParentProcessId -eq $parent.ProcessId -and $_.CreationDate -ge $parent.CreationDate -and
                $found.ProcessId -notcontains $_.ProcessId })
    }
    , [int[]]@($found | ForEach-Object { $_.ProcessId })
}

# Private memory, as `cargo xtask bench` counts it, and the part that is in RAM, as Task Manager shows it. In MB.
function Get-Memory([int[]]$family) {
    $private = 0; $resident = 0
    if ($family.Count) {
        $filter = ($family | ForEach-Object { "IDProcess=$_" }) -join ' OR '
        foreach ($it in Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter $filter) {
            $private += $it.PrivateBytes; $resident += $it.WorkingSetPrivate
        }
    }
    [pscustomobject]@{ Private = $private / 1MB; InRam = $resident / 1MB; Processes = $family.Count }
}

function Stop-Family([string]$folder) {
    foreach ($id in (Get-Family $folder)) { Stop-Process -Id $id -Force -ErrorAction SilentlyContinue }
    $end = (Get-Date).AddSeconds(10)
    while ((Get-Family $folder).Count) {
        if ((Get-Date) -gt $end) { throw "$folder does not end" }
        Start-Sleep -Milliseconds 100
    }
}

function Get-Median($values) {
    $sorted = @($values | Sort-Object); $half = [int][math]::Floor($sorted.Count / 2)
    if ($sorted.Count % 2) { $sorted[$half] } else { ($sorted[$half - 1] + $sorted[$half]) / 2 }
}

$data = Join-Path ([IO.Path]::GetTempPath()) "leview-photos-$PID"
$kept = Join-Path $data 'kept'; $alone = Join-Path $data 'alone'
$null = New-Item -ItemType Directory $kept, $alone
$settings = '{{"version":1,"background":{0},"default_app_offer_done":true,"update_check":false}}'
[IO.File]::WriteAllText("$kept\settings.json", ($settings -f 'true'))
[IO.File]::WriteAllText("$alone\settings.json", ($settings -f 'false'))

$programs = @(
    @{
        Name = 'Leview'; Folder = (Split-Path $leview) + '\'
        Closed = [Eye]::Program($leview, $photo, $alone)
        # As Windows starts it with the user.
        Wait = [Eye]::Program($leview, '--background', $kept)
        Ready = [Eye]::Program($leview, $photo, $kept)
    },
    @{
        Name = 'Photos'; Folder = $package.InstallLocation + '\'
        Closed = [Eye]::Packaged($kind, $photo)
        # It has no such thing: what it leaves after closing its window.
        Wait = $null
        Ready = [Eye]::Packaged($kind, $photo)
    }
)
foreach ($it in $programs) { if ((Get-Family $it.Folder).Count) { throw "$($it.Name) is running: close it first" } }

$shell = New-Object -ComObject Shell.Application
$results = @()
$width = 0; $height = 0
try {
    $shell.MinimizeAll(); Start-Sleep 2
    # Where each window is, and once so that Windows has both in its cache. This one does not count.
    foreach ($it in $programs) {
        $it.Closed.Invoke(); Start-Sleep 8
        $place = New-Object Eye+Rect
        $window = [Eye]::Window((Get-Family $it.Folder), [ref]$place)
        if ($window -eq [IntPtr]::Zero) { throw "$($it.Name) has no window" }
        $it.X = [int](($place.Left + $place.Right) / 2); $it.Y = [int](($place.Top + $place.Bottom) / 2)
        Write-Host ("{0}: window of {1} x {2}" -f $it.Name, ($place.Right - $place.Left), ($place.Bottom - $place.Top))
        $width = [math]::Max($width, $place.Right - $place.Left)
        $height = [math]::Max($height, $place.Bottom - $place.Top)
        if ($Pictures) { [Eye]::Save($place, (Join-Path $Pictures "$($it.Name).png")) }
        [Eye]::Close($window); Start-Sleep 2
        Stop-Family $it.Folder
    }
    for ($run = 1; $run -le $Runs; $run++) {
        # Neither always goes after the other.
        $order = if ($run % 2) { 0, 1 } else { 1, 0 }
        foreach ($it in $programs[$order]) {
            $row = [ordered]@{ Program = $it.Name; Run = $run }
            foreach ($state in 'Closed', 'Ready') {
                if ($state -eq 'Ready') {
                    if ($it.Wait) { Stop-Family $it.Folder; $it.Wait.Invoke() }
                    Start-Sleep 4
                    $idle = Get-Memory (Get-Family $it.Folder)
                    $row.IdlePrivate = $idle.Private; $row.IdleInRam = $idle.InRam; $row.IdleProcesses = $idle.Processes
                }
                $step = 0.0
                $row["$state"] = [Eye]::Time($it.$state, $it.X, $it.Y, 4000, [ref]$step)
                $row["${state}Step"] = $step
                if ($row["$state"] -lt 0) { throw "$($it.Name): the image was not seen" }
                $family = Get-Family $it.Folder
                $place = New-Object Eye+Rect
                $window = [Eye]::Window($family, [ref]$place)
                # The memory of a window depends on its size, so both have that of the largest one.
                [Eye]::Resize($window, $width, $height); Start-Sleep 2
                $used = Get-Memory (Get-Family $it.Folder)
                $row["${state}Private"] = $used.Private; $row["${state}InRam"] = $used.InRam
                [Eye]::Close($window); Start-Sleep 1
            }
            Stop-Family $it.Folder
            $results += [pscustomobject]$row
            Write-Host ("{0,2} {1,-7} closed {2,5:N0} ms, ready {3,5:N0} ms" -f $run, $it.Name, $row.Closed, $row.Ready)
        }
    }
} finally {
    foreach ($it in $programs) { Stop-Family $it.Folder }
    $shell.UndoMinimizeAll()
    Remove-Item -Recurse -Force $data
}

Write-Host "`nImage of 12 megapixels, $Runs runs: median (lowest to highest). Photos $($package.Version)`n"
$rows = [ordered]@{
    'On screen, with the program closed (ms)' = 'Closed'
    'On screen, with the program waiting (ms)' = 'Ready'
    'Private memory with the image open (MB)' = 'ClosedPrivate'
    '  of it in RAM (MB)' = 'ClosedInRam'
    'Private memory without windows (MB)' = 'IdlePrivate'
    '  of it in RAM, without windows (MB)' = 'IdleInRam'
    'Processes without windows' = 'IdleProcesses'
    'Longest time between two looks (ms)' = 'ClosedStep'
}
foreach ($name in $rows.Keys) {
    $line = '{0,-42}' -f $name
    foreach ($program in 'Leview', 'Photos') {
        $values = @($results | Where-Object Program -eq $program | ForEach-Object { $_.($rows[$name]) })
        $ends = $values | Measure-Object -Minimum -Maximum
        $line += '{0,-30}' -f ('{0} {1:N0} ({2:N0} to {3:N0})' -f $program, (Get-Median $values), $ends.Minimum, $ends.Maximum)
    }
    Write-Host $line
}
