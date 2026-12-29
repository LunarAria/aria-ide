# Shared by the scripts that drive the real window. Needs $Exe and $Out.
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public static class Win {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr h, System.Text.StringBuilder s, int n);
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint flags, int x, int y, uint data, UIntPtr extra);
  [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
}
"@
[void][Win]::SetProcessDPIAware()
$Exe = Resolve-Path $Exe
New-Item -ItemType Directory -Force $Out | Out-Null
$dir = Join-Path $env:TEMP "aria-smoke"
Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue
New-Item -ItemType Directory $dir | Out-Null

function Shot($name) {
  $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
  $image = [System.Drawing.Bitmap]::new($b.Width, $b.Height)
  [System.Drawing.Graphics]::FromImage($image).CopyFromScreen(0, 0, 0, 0, $image.Size)
  $image.Save((Join-Path $Out "$name.png"))
  # A small copy in the log shows the result without downloading anything.
  $small = [System.Drawing.Bitmap]::new($image, [int]($b.Width * 0.8), [int]($b.Height * 0.8))
  $bytes = [IO.MemoryStream]::new()
  $small.Save($bytes, [System.Drawing.Imaging.ImageFormat]::Jpeg)
  Write-Host "SHOT $name $([Convert]::ToBase64String($bytes.ToArray()))"
}
function Start-Aria($file) {
  $with = if ($file) { @{ ArgumentList = "`"$file`"" } } else { @{} }
  $p = Start-Process $Exe -PassThru @with
  foreach ($i in 1..100) {
    Start-Sleep -Milliseconds 100
    $p.Refresh()
    if ($p.HasExited) { throw "aria.exe exited with code $($p.ExitCode)" }
    if ($p.MainWindowHandle -ne 0) { break }
  }
  if ($p.MainWindowHandle -eq 0) { Shot "no-window"; throw "no window appeared" }
  Start-Sleep 3
  [void][Win]::SetForegroundWindow($p.MainWindowHandle)
  Start-Sleep 1
  $p
}
function Keys($text) { [System.Windows.Forms.SendKeys]::SendWait($text); Start-Sleep -Milliseconds 700 }
function Place($p) { $r = [Win+Rect]::new(); [void][Win]::GetWindowRect($p.MainWindowHandle, [ref]$r); $r }
function Move-Mouse($x, $y) { [void][Win]::SetCursorPos($x, $y); Start-Sleep -Milliseconds 150 }
function Press($down) { [Win]::mouse_event($(if ($down) { 2 } else { 4 }), 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 150 }
# Click at a point measured from the window's top left corner.
function Click($p, $x, $y) {
  $r = Place $p
  Move-Mouse ($r.Left + $x - 3) ($r.Top + $y)
  Move-Mouse ($r.Left + $x) ($r.Top + $y)
  Press $true; Press $false
  Start-Sleep 2
}
function Front {
  $text = [System.Text.StringBuilder]::new(256)
  [void][Win]::GetWindowText([Win]::GetForegroundWindow(), $text, 256)
  $text.ToString()
}
function Check($what, $ok) {
  if (-not $ok) { Shot "failed"; throw "FAILED: $what" }
  Write-Host "ok: $what"
}
