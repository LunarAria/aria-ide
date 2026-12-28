// Package claude fills the agent slot by running the Claude Code installed in WSL.
// It never reads, copies or stores the Claude login. Claude Code handles that itself.
package claude

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"time"

	"workbench/internal/slot"
)

// Any of these would take priority over the plan login, and could bill you separately.
var overrides = []string{
	"ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "ANTHROPIC_BASE_URL", "ANTHROPIC_PROFILE",
	"ANTHROPIC_FEDERATION_RULE_ID", "ANTHROPIC_ORGANIZATION_ID",
	"CLAUDE_CODE_USE_BEDROCK", "CLAUDE_CODE_USE_VERTEX", "CLAUDE_CODE_USE_FOUNDRY",
}

type agent struct {
	env     []string
	timeout time.Duration
}

func Plugin() slot.Plugin {
	return slot.Plugin{ID: "claude", Name: "Claude Code", Agent: agent{env: os.Environ(), timeout: 90 * time.Second}}
}

func planEnv(env []string) (clean, removed []string) {
	for _, entry := range env {
		name, value, _ := strings.Cut(entry, "=")
		hidden := false
		for _, o := range overrides {
			hidden = hidden || name == o
		}
		if !hidden {
			clean = append(clean, entry)
		} else if value != "" {
			removed = append(removed, name)
		}
	}
	return clean, removed
}

func lookup(env []string, name string) string {
	for _, entry := range env {
		if n, v, _ := strings.Cut(entry, "="); n == name {
			return v
		}
	}
	return ""
}

func find(env []string) string {
	dirs := filepath.SplitList(lookup(env, "PATH"))
	if home := lookup(env, "HOME"); home != "" {
		// Claude Code's installer puts it here, which may not be on PATH when Windows starts us.
		dirs = append([]string{filepath.Join(home, ".local", "bin")}, dirs...)
	}
	for _, dir := range dirs {
		// Skip Windows programs that WSL adds to PATH: we want the Linux install.
		if !filepath.IsAbs(dir) || strings.HasPrefix(dir, "/mnt/") {
			continue
		}
		file := filepath.Join(dir, "claude")
		if info, err := os.Stat(file); err == nil && info.Mode().IsRegular() && info.Mode()&0o111 != 0 {
			return file
		}
	}
	return ""
}

func fail(reason, fix string) slot.CheckResult { return slot.CheckResult{Reason: reason, Fix: fix} }

func run(ctx context.Context, env []string, dir, stdin, program string, args ...string) (stdout, stderr string, err error) {
	cmd := exec.CommandContext(ctx, program, args...)
	var out, errOut bytes.Buffer
	cmd.Env, cmd.Dir, cmd.Stdin, cmd.Stdout, cmd.Stderr = env, dir, strings.NewReader(stdin), &out, &errOut
	cmd.WaitDelay = 2 * time.Second
	err = cmd.Run()
	return out.String(), errOut.String(), err
}

// Check asks Claude for one short reply and reports whether your plan was used.
func (a agent) Check(ctx context.Context) slot.CheckResult {
	ctx, cancel := context.WithTimeout(ctx, a.timeout)
	defer cancel()
	env, removed := planEnv(a.env)
	program := find(env)
	if program == "" {
		return fail("Claude Code is not installed in WSL.", "curl -fsSL https://claude.ai/install.sh | bash")
	}

	// This exits with an error when signed out, but still prints its answer.
	out, _, _ := run(ctx, env, "", "", program, "auth", "status", "--json")
	var auth struct {
		LoggedIn         bool
		AuthMethod       string
		SubscriptionType string
	}
	if json.Unmarshal([]byte(out), &auth) != nil {
		return fail("Couldn't read Claude Code's sign-in status.", "claude doctor")
	}
	if !auth.LoggedIn {
		return fail("Claude Code is not signed in.", "claude auth login")
	}
	if auth.AuthMethod != "claude.ai" && auth.AuthMethod != "oauth_token" {
		return fail("Claude Code is signed in with \""+auth.AuthMethod+"\", not your Claude plan.", "claude auth logout && claude auth login")
	}

	dir, err := os.MkdirTemp("", "workbench-check-")
	if err != nil {
		return fail("Couldn't create a temporary folder: "+err.Error(), "df -h /tmp")
	}
	defer os.RemoveAll(dir)
	out, errOut, runErr := run(ctx, env, dir, "Reply with exactly these two words: workbench ready", program,
		"--print", "--output-format", "stream-json", "--verbose",
		"--tools", "", // no file or shell access for this test
		"--strict-mcp-config",   // no connected tools either
		"--setting-sources", "", // ignore settings files, which could supply an API key
		"--no-session-persistence")
	if errors.Is(ctx.Err(), context.DeadlineExceeded) {
		return fail("Claude did not answer in time.", "claude doctor")
	}

	var model, reply, problem string
	ok := false
	for _, line := range strings.Split(out, "\n") {
		var m struct {
			Type, Subtype, Model, Result string
			IsError                      bool `json:"is_error"`
			Errors                       []string
		}
		if json.Unmarshal([]byte(line), &m) != nil {
			continue
		}
		if m.Type == "system" && m.Subtype == "init" {
			model = m.Model
		}
		if m.Type == "result" {
			ok = m.Subtype == "success" && !m.IsError
			reply = strings.TrimSpace(m.Result)
			problem = strings.Join(append(m.Errors, m.Result), " ")
		}
	}
	if !ok || runErr != nil {
		problem = strings.TrimSpace(problem)
		if problem == "" {
			problem = strings.TrimSpace(errOut)
		}
		if problem == "" {
			problem = "no reply arrived"
		}
		return fail("Claude returned an error: "+problem, "claude doctor")
	}
	return slot.CheckResult{OK: true, Reply: reply, Plan: orUnknown(auth.SubscriptionType), Login: auth.AuthMethod, Model: orUnknown(model), Ignored: removed}
}

func orUnknown(s string) string {
	if s == "" {
		return "not reported"
	}
	return s
}
