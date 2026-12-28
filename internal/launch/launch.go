// Package launch holds what the Windows window and the WSL core must agree on.
package launch

import (
	"bufio"
	"encoding/json"
	"errors"
	"io"
	"net/url"
	"path"
	"strings"
)

const readyPrefix = "WORKBENCH_READY "

type Config struct {
	Distro string `json:"distro"`
	Core   string `json:"core"`
}

// WSLArgs starts the core directly. No shell reads these values.
func WSLArgs(c Config) ([]string, error) {
	if !path.IsAbs(c.Core) {
		return nil, errors.New("window.json must give the full Linux path of the core")
	}
	if c.Distro == "" || strings.HasPrefix(c.Distro, "-") {
		return nil, errors.New("window.json must name the Linux distribution")
	}
	return []string{"-d", c.Distro, "--exec", c.Core, "serve"}, nil
}

func ReadyLine(openURL string) string { return readyPrefix + openURL }

// WaitReady reads the core's output until it gives the address to open.
func WaitReady(r io.Reader) (string, error) {
	lines := bufio.NewScanner(r)
	for lines.Scan() {
		if address, found := strings.CutPrefix(strings.TrimSpace(lines.Text()), readyPrefix); found {
			u, err := url.Parse(address)
			if err != nil || u.Scheme != "http" || u.Hostname() != "127.0.0.1" {
				return "", errors.New("the core gave an unexpected address")
			}
			return address, nil
		}
	}
	return "", errors.New("the core stopped before it was ready")
}

func ParseConfig(data []byte) (c Config, err error) { err = json.Unmarshal(data, &c); return }
