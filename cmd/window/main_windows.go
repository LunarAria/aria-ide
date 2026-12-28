// The Windows side. It starts the core in WSL, then opens it in its own Microsoft Edge app window.
package main

import (
	"bytes"
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"syscall"
	"time"
	"unsafe"

	"workbench/internal/launch"
)

var (
	user32      = syscall.NewLazyDLL("user32.dll")
	kernel32    = syscall.NewLazyDLL("kernel32.dll")
	messageBox  = user32.NewProc("MessageBoxW")
	createMutex = kernel32.NewProc("CreateMutexW")
)

func main() {
	if alreadyRunning() {
		show("Workbench is already open.")
		return
	}
	if err := run(); err != nil {
		show("Workbench couldn't start.\n\n" + err.Error())
		os.Exit(1)
	}
}

func run() error {
	program, err := os.Executable()
	if err != nil {
		return err
	}
	data, err := os.ReadFile(filepath.Join(filepath.Dir(program), "window.json"))
	if err != nil {
		return err
	}
	config, err := launch.ParseConfig(data)
	if err != nil {
		return fmt.Errorf("window.json: %w", err)
	}
	args, err := launch.WSLArgs(config)
	if err != nil {
		return err
	}
	edge, err := findEdge()
	if err != nil {
		return err
	}

	core := exec.Command(filepath.Join(os.Getenv("SystemRoot"), "System32", "wsl.exe"), args...)
	core.Env = append(os.Environ(), "WSL_UTF8=1")
	core.SysProcAttr = &syscall.SysProcAttr{HideWindow: true}
	var log bytes.Buffer
	core.Stderr = &log
	input, err := core.StdinPipe()
	if err != nil {
		return err
	}
	output, err := core.StdoutPipe()
	if err != nil {
		return err
	}
	if err := core.Start(); err != nil {
		return err
	}
	stop := func() {
		input.Close() // tells the core to stop
		timer := time.AfterFunc(5*time.Second, func() { core.Process.Kill() })
		core.Wait()
		timer.Stop()
	}

	type ready struct {
		url string
		err error
	}
	started := make(chan ready, 1)
	go func() {
		url, err := launch.WaitReady(output)
		started <- ready{url, err}
	}()
	var r ready
	select {
	case r = <-started:
	case <-time.After(time.Minute): // the first start of WSL can be slow
		r.err = errors.New("WSL did not answer within a minute")
	}
	if r.err != nil {
		stop()
		return fmt.Errorf("%w\n\n%s", r.err, log.String())
	}

	// Its own profile keeps this window apart from your normal browsing.
	profile := filepath.Join(os.Getenv("LOCALAPPDATA"), "Workbench", "edge")
	window := exec.Command(edge, "--app="+r.url, "--user-data-dir="+profile, "--no-first-run", "--no-default-browser-check",
		"--disable-extensions", "--disable-background-mode", "--window-size=1100,760")
	err = window.Run() // returns when you close the window
	stop()
	if err != nil {
		return fmt.Errorf("Microsoft Edge: %w", err)
	}
	return nil
}

func findEdge() (string, error) {
	for _, root := range []string{os.Getenv("ProgramFiles(x86)"), os.Getenv("ProgramFiles"), os.Getenv("LOCALAPPDATA")} {
		file := filepath.Join(root, "Microsoft", "Edge", "Application", "msedge.exe")
		if _, err := os.Stat(file); root != "" && err == nil {
			return file, nil
		}
	}
	return "", errors.New("Microsoft Edge was not found")
}

func alreadyRunning() bool {
	name, _ := syscall.UTF16PtrFromString(`Local\PersonalWorkbench`)
	_, _, err := createMutex.Call(0, 0, uintptr(unsafe.Pointer(name))) // released when we exit
	return err == syscall.ERROR_ALREADY_EXISTS
}

func show(text string) {
	body, err := syscall.UTF16PtrFromString(text)
	if err != nil {
		return
	}
	title, _ := syscall.UTF16PtrFromString("Workbench")
	messageBox.Call(0, uintptr(unsafe.Pointer(body)), uintptr(unsafe.Pointer(title)), 0)
}
