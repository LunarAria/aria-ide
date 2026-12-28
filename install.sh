#!/usr/bin/env bash
# Tests and builds Workbench, then puts the window on the Windows side. Run it inside WSL.
set -euo pipefail
cd "$(dirname "$0")"
export GOTOOLCHAIN=local GOPROXY=off GOFLAGS=-mod=readonly CGO_ENABLED=0   # nothing is downloaded

go test ./...
go build -trimpath -o bin/workbench ./cmd/workbench
GOOS=windows GOARCH=amd64 go build -trimpath -ldflags=-H=windowsgui -o bin/Workbench.exe ./cmd/window
echo "Built bin/workbench and bin/Workbench.exe"

if [[ -z "${WSL_DISTRO_NAME:-}" ]]; then
  echo "This isn't WSL, so the window was not installed."; exit 0
fi
home=$(cd /mnt/c && cmd.exe /d /c 'echo %USERPROFILE%' 2>/dev/null | tr -d '\r')
target="$(wslpath -u "$home")/Workbench"
mkdir -p "$target"
cp bin/Workbench.exe "$target/Workbench.exe"
printf '{\n  "distro": "%s",\n  "core": "%s"\n}\n' "$WSL_DISTRO_NAME" "$PWD/bin/workbench" > "$target/window.json"
echo "Installed. Open $home\\Workbench\\Workbench.exe"
