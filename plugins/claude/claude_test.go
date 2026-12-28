package claude

import (
	"context"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

const signedIn = `{"loggedIn":true,"authMethod":"claude.ai","subscriptionType":"pro"}`

// fake installs a stand-in for Claude Code that records what it was given.
func fake(t *testing.T, status, body string) (agent, string) {
	t.Helper()
	home := t.TempDir()
	bin := filepath.Join(home, ".local", "bin")
	if err := os.MkdirAll(bin, 0o755); err != nil {
		t.Fatal(err)
	}
	script := fmt.Sprintf("#!/bin/sh\nif [ \"$1\" = auth ]; then echo '%s'; exit 0; fi\ncat > %[2]s/prompt; env > %[2]s/env; pwd > %[2]s/dir\n%[3]s\n", status, home, body)
	if err := os.WriteFile(filepath.Join(bin, "claude"), []byte(script), 0o755); err != nil {
		t.Fatal(err)
	}
	return agent{env: []string{"HOME=" + home, "PATH=/usr/bin:/bin", "ANTHROPIC_API_KEY=test-only"}, timeout: 5 * time.Second}, home
}

func TestPassUsesPlanAndHidesKey(t *testing.T) {
	a, home := fake(t, signedIn, `echo '{"type":"system","subtype":"init","model":"m"}'; echo '{"type":"result","subtype":"success","is_error":false,"result":"workbench ready"}'`)
	r := a.Check(context.Background())
	if !r.OK || r.Reply != "workbench ready" || r.Plan != "pro" || r.Model != "m" || len(r.Ignored) != 1 {
		t.Fatalf("%+v", r)
	}
	env, _ := os.ReadFile(filepath.Join(home, "env"))
	if strings.Contains(string(env), "ANTHROPIC_API_KEY") {
		t.Fatal("the API key reached Claude Code")
	}
	dir, _ := os.ReadFile(filepath.Join(home, "dir"))
	if _, err := os.Stat(strings.TrimSpace(string(dir))); !os.IsNotExist(err) {
		t.Fatal("the temporary folder was left behind")
	}
}

func TestFailures(t *testing.T) {
	cases := map[string][3]string{
		"signed out": {`{"loggedIn":false,"authMethod":"none"}`, "", "not signed in"},
		"api key":    {`{"loggedIn":true,"authMethod":"api_key"}`, "", "not your Claude plan"},
		"bad status": {`oops`, "", "sign-in status"},
		"limit":      {signedIn, `echo '{"type":"result","subtype":"success","is_error":true,"result":"Limit reached"}'; exit 1`, "Limit reached"},
		"crash":      {signedIn, `echo broken >&2; exit 2`, "broken"},
	}
	for name, c := range cases {
		a, _ := fake(t, c[0], c[1])
		if r := a.Check(context.Background()); r.OK || !strings.Contains(r.Reason, c[2]) || r.Fix == "" {
			t.Errorf("%s: %+v", name, r)
		}
	}
	if r := (agent{env: []string{"PATH=/mnt/c/x"}, timeout: time.Second}).Check(context.Background()); !strings.Contains(r.Reason, "not installed") {
		t.Errorf("%+v", r)
	}
	a, _ := fake(t, signedIn, "exec sleep 20")
	a.timeout = 300 * time.Millisecond
	if r := a.Check(context.Background()); !strings.Contains(r.Reason, "in time") {
		t.Errorf("%+v", r)
	}
}
