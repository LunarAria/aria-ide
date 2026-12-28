// The core. Runs in WSL and is normally started by the Windows window.
package main

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"time"

	"workbench/internal/core"
	"workbench/internal/launch"
	"workbench/internal/slot"
	"workbench/plugins/claude"
)

// Add a plugin here, then choose it in workbench.json.
var available = []slot.Plugin{claude.Plugin()}

func main() {
	command := "serve"
	if len(os.Args) > 1 {
		command = os.Args[1]
	}
	var err error
	switch command {
	case "serve":
		err = serve()
	case "check-claude":
		err = checkClaude()
	default:
		err = fmt.Errorf("unknown command %q. Use serve or check-claude", command)
	}
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}

func serve() error {
	program, err := os.Executable()
	if err != nil {
		return err
	}
	// The program is in bin/, so its settings are one folder up.
	data, err := os.ReadFile(filepath.Join(filepath.Dir(program), "..", "workbench.json"))
	if err != nil {
		return err
	}
	var config struct{ Slots map[string]string }
	if err := json.Unmarshal(data, &config); err != nil {
		return fmt.Errorf("workbench.json: %w", err)
	}
	slots, err := slot.Fill(config.Slots, available)
	if err != nil {
		return err
	}
	listener, err := net.Listen("tcp4", "127.0.0.1:0") // this machine only, on any free port
	if err != nil {
		return err
	}
	app := core.New(listener.Addr().String(), slots)
	server := &http.Server{Handler: app.Handler(), ReadHeaderTimeout: 5 * time.Second}
	go func() {
		// The window holds our input open. When it closes, we stop.
		io.Copy(io.Discard, os.Stdin)
		server.Close()
	}()
	fmt.Println(launch.ReadyLine(app.OpenURL()))
	if err := server.Serve(listener); !errors.Is(err, http.ErrServerClosed) {
		return err
	}
	return nil
}

func checkClaude() error {
	fmt.Println("Asking Claude for a two-word reply on your plan...")
	r := claude.Plugin().Agent.Check(context.Background())
	if !r.OK {
		return fmt.Errorf("\nFAIL  %s\n      Try: %s", r.Reason, r.Fix)
	}
	fmt.Printf("\nPASS  Claude replied: %s\n      Plan: %s   Login: %s   Model: %s\n", r.Reply, r.Plan, r.Login, r.Model)
	if len(r.Ignored) > 0 {
		fmt.Printf("      Ignored for this app: %s\n", strings.Join(r.Ignored, ", "))
	}
	return nil
}
