# Drives the real window: opens files, types, saves, and takes screenshots.
param([string]$Exe, [string]$Out)
. "$PSScriptRoot/common.ps1"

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
