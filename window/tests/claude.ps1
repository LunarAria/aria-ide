# Clicks Test Claude in the real window, with a real WSL and a stand-in for Claude Code.
param([string]$Exe, [string]$Out)
. "$PSScriptRoot/common.ps1"

function Front-Changes($p, $seconds) {
  foreach ($i in 1..($seconds * 2)) {
    Start-Sleep -Milliseconds 500
    if ((Front) -notlike "*Aria IDE") { return $true }
  }
  $false
}
$p = Start-Aria $null

# Without Claude Code, the window says how to install it.
Click $p 150 13
Check "an answer arrives without Claude Code" (Front-Changes $p 90)
Start-Sleep 1
Shot "5-claude-missing"
Keys "{ENTER}"
Start-Sleep 1
Check "the install command is copied" ((Get-Clipboard -Raw) -like "curl -fsSL https://claude.ai/install.sh*")

# With it, the reply is shown.
$fake = Join-Path $dir "claude"
[IO.File]::WriteAllText($fake, @'
#!/bin/sh
if [ "$1" = auth ]; then
  echo '{'; echo '  "loggedIn": true, "authMethod": "claude.ai", "subscriptionType": "pro"'; echo '}'; exit 0
fi
cat > /root/prompt
echo '{"type":"system","subtype":"init","model":"stand-in"}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"aria ready"}'
'@.Replace("`r", ""))
$linux = "/mnt/" + $fake.Substring(0, 1).ToLower() + $fake.Substring(2).Replace("\", "/")
wsl.exe --exec /bin/mkdir -p /root/.local/bin
wsl.exe --exec /usr/bin/install -m 755 $linux /root/.local/bin/claude
[void][Win]::SetForegroundWindow($p.MainWindowHandle)
Start-Sleep 1
Click $p 150 13
Check "an answer arrives with Claude Code" (Front-Changes $p 60)
Start-Sleep 1
Shot "6-claude-works"
Check "Claude was asked" ((wsl.exe --exec /bin/cat /root/prompt) -like "*aria ready*")
Keys "{ENTER}"
Start-Sleep 1

# Closing the window stops the core and leaves nothing in WSL.
Keys "%{F4}"
Check "the window closes" ($p.WaitForExit(5000))
Start-Sleep 4
$left = wsl.exe --exec /bin/ls -A /root/.cache/aria
Check "no core file is left behind ($left)" (-not $left)
$running = wsl.exe --exec /bin/ps -eo args
Check "the core has stopped" (-not ($running -match "aria/core"))
