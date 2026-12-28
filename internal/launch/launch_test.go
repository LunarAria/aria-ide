package launch

import (
	"strings"
	"testing"
)

func TestLaunch(t *testing.T) {
	c, err := ParseConfig([]byte(`{"distro":"Ubuntu","core":"/home/me/my app/workbench"}`))
	args, err2 := WSLArgs(c)
	if err != nil || err2 != nil || strings.Join(args, "|") != "-d|Ubuntu|--exec|/home/me/my app/workbench|serve" {
		t.Fatal(args, err, err2)
	}
	for _, bad := range []Config{{}, {Distro: "Ubuntu", Core: "bin/x"}, {Distro: "--exec", Core: "/x"}} {
		if _, err := WSLArgs(bad); err == nil {
			t.Errorf("accepted %+v", bad)
		}
	}
	got, err := WaitReady(strings.NewReader("hello\n" + ReadyLine("http://127.0.0.1:1/open?ticket=t") + "\r\n"))
	if err != nil || got != "http://127.0.0.1:1/open?ticket=t" {
		t.Fatal(got, err)
	}
	for _, bad := range []string{"", ReadyLine("https://evil.example/") + "\n"} {
		if _, err := WaitReady(strings.NewReader(bad)); err == nil {
			t.Errorf("accepted %q", bad)
		}
	}
}
