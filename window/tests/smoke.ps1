# Drives the real window: opens files, types, saves, and takes screenshots.
param([string]$Exe, [string]$Out)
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
  $p = Start-Process $Exe -ArgumentList "`"$file`"" -PassThru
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

# Type and save, keeping Windows line endings.
$file = Join-Path $dir "notes.txt"
[IO.File]::WriteAllText($file, "first line`r`nsecond line`r`n")
$p = Start-Aria $file
Check "title shows the file" ($p.MainWindowTitle -like "notes.txt*")
Keys "hello "
$p.Refresh()
Check "title marks unsaved changes" ($p.MainWindowTitle -like "$([char]0x2022) notes.txt*")
Shot "1-edited"
Check "nothing is written before saving" ([IO.File]::ReadAllText($file) -eq "first line`r`nsecond line`r`n")
Keys "^s"
$p.Refresh()
Check "saved with the same line endings" ([IO.File]::ReadAllText($file) -eq "hello first line`r`nsecond line`r`n")
Check "title is clean after saving" ($p.MainWindowTitle -like "notes.txt*")

# The title bar buttons answer real mouse clicks.
$other = Join-Path $dir "other.txt"
[IO.File]::WriteAllText($other, "other file")
Click $p 36 13
Shot "open-clicked"
Check "clicking Open shows the file picker (front window: $(Front))" ((Front) -eq "Open")
Keys ($other -replace "~", "{~}")
Keys "{ENTER}"
Start-Sleep 2
$p.Refresh()
Check "the picked file opens" ($p.MainWindowTitle -like "other.txt*")
Keys "new "
Click $p 89 13
Check "clicking Save saves" ([IO.File]::ReadAllText($other) -eq "new other file")

# The same picker from the keyboard, and a name for a new file.
Keys "^o"
Start-Sleep 2
Check "Ctrl+O shows the file picker (front window: $(Front))" ((Front) -eq "Open")
Keys "{ESC}"
Keys "^n"
Keys "brand new"
Keys "^s"
Start-Sleep 2
Check "a new file asks for a name (front window: $(Front))" ((Front) -like "Save*")
$new = Join-Path $dir "new.txt"
Keys ($new -replace "~", "{~}")
Keys "{ENTER}"
Start-Sleep 2
Check "the new file is written" ((Test-Path $new) -and [IO.File]::ReadAllText($new) -eq "brand new")

# The rest of the title bar still drags the window.
$before = Place $p
Move-Mouse ($before.Left + 400) ($before.Top + 13)
Press $true
foreach ($i in 1..10) { Move-Mouse ($before.Left + 400 + 4 * $i) ($before.Top + 13 + 4 * $i) }
Press $false
$after = Place $p
Check "dragging the title bar moves the window" ($after.Left -ne $before.Left)
Keys "%{F4}"
Check "window closes after the button checks" ($p.WaitForExit(5000))
$p = Start-Aria $file

# Closing with unsaved edits asks first, and Cancel keeps the window.
Keys "more "
Keys "%{F4}"
Start-Sleep 1
Shot "2-unsaved"
$p.Refresh()
Check "closing with edits does not quit" (-not $p.HasExited)
Keys "{ESC}"
Check "cancel keeps the window" (-not $p.HasExited)
Keys "^z"
Keys "^s"
Keys "%{F4}"
Check "a saved window closes" ($p.WaitForExit(5000))
Write-Host "text now: $([IO.File]::ReadAllText($file))"
Check "undo restored the text" ([IO.File]::ReadAllText($file) -eq "hello first line`r`nsecond line`r`n")

# A large file: 50,000 lines.
$big = Join-Path $dir "big.rs"
[IO.File]::WriteAllText($big, ((1..50000 | ForEach-Object { "    let value_$_ = compute($_); // line $_" }) -join "`n"))
$p = Start-Aria $big
Keys "^{END}"
Keys "typed at the end"
Shot "3-large"
Keys "^s"
Check "large file saved" ([IO.File]::ReadAllText($big).EndsWith("// line 50000typed at the end"))
$p.Refresh()
Write-Host "memory with 50,000 lines: $([int]($p.WorkingSet64 / 1MB)) MB"
Keys "%{F4}"
Check "large file closes" ($p.WaitForExit(5000))

# A binary file is refused, not damaged.
$bin = Join-Path $dir "data.bin"
[IO.File]::WriteAllBytes($bin, [byte[]](1, 0, 2, 0))
$p = Start-Aria $bin
Shot "4-refused"
Stop-Process $p
Check "binary file untouched" ((Get-Item $bin).Length -eq 4)
