# Lists capturable top-level windows as "<handle><TAB><title>", one per line.
# Skips invisible, cloaked (e.g. suspended UWP apps) and tool windows.
$ErrorActionPreference = 'Stop'

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

public static class IrpWindows {
    private delegate bool EnumProc(IntPtr hWnd, IntPtr lParam);

    [DllImport("user32.dll")] private static extern bool EnumWindows(EnumProc proc, IntPtr lParam);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll")] private static extern int GetWindowTextLength(IntPtr hWnd);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetWindowText(IntPtr hWnd, StringBuilder text, int max);
    [DllImport("user32.dll", EntryPoint = "GetWindowLongW")]
    private static extern int GetWindowLong(IntPtr hWnd, int index);
    [DllImport("dwmapi.dll")]
    private static extern int DwmGetWindowAttribute(IntPtr hWnd, int attr, out int value, int size);

    public static List<string> List() {
        var result = new List<string>();
        EnumWindows((h, l) => {
            if (!IsWindowVisible(h)) return true;
            int len = GetWindowTextLength(h);
            if (len == 0) return true;

            int cloaked; // DWMWA_CLOAKED = 14
            if (DwmGetWindowAttribute(h, 14, out cloaked, 4) == 0 && cloaked != 0) return true;

            int ex = GetWindowLong(h, -20); // GWL_EXSTYLE
            bool toolWindow = (ex & 0x80) != 0;   // WS_EX_TOOLWINDOW
            bool appWindow = (ex & 0x40000) != 0; // WS_EX_APPWINDOW
            if (toolWindow && !appWindow) return true;

            var title = new StringBuilder(len + 1);
            GetWindowText(h, title, title.Capacity);
            result.Add(h.ToInt64() + "\t" + title);
            return true;
        }, IntPtr.Zero);
        return result;
    }
}
'@

[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
[IrpWindows]::List() | ForEach-Object { $_ }
