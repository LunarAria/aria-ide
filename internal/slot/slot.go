// Package slot defines what a plugin can provide. The core uses only these interfaces.
package slot

import (
	"context"
	"fmt"
)

var Names = []string{"agent", "tasks", "codeHost", "workspace", "terminal", "editor"}

// Agent is the first slot. The others get an interface when their first plugin is built.
type Agent interface {
	Check(ctx context.Context) CheckResult
}

type CheckResult struct {
	OK      bool     `json:"ok"`
	Reason  string   `json:"reason,omitempty"`
	Fix     string   `json:"fix,omitempty"`
	Reply   string   `json:"reply,omitempty"`
	Plan    string   `json:"plan,omitempty"`
	Login   string   `json:"login,omitempty"`
	Model   string   `json:"model,omitempty"`
	Ignored []string `json:"ignored,omitempty"`
}

type Plugin struct {
	ID    string `json:"id"`
	Name  string `json:"name"`
	Agent Agent  `json:"-"`
}

func (p Plugin) provides(name string) bool { return name == "agent" && p.Agent != nil }

// Filled is a slot after loading: a plugin, an error, or empty.
type Filled struct {
	Plugin *Plugin `json:"plugin"`
	Error  string  `json:"error,omitempty"`
}

// Fill matches the choices in workbench.json with the available plugins.
// A bad choice marks its own slot and leaves the rest working.
func Fill(choices map[string]string, available []Plugin) (map[string]Filled, error) {
	filled := map[string]Filled{}
	for _, name := range Names {
		filled[name] = Filled{}
	}
	for name, id := range choices {
		if _, known := filled[name]; !known {
			return nil, fmt.Errorf("workbench.json has an unknown slot %q", name)
		}
		if id == "" {
			continue
		}
		filled[name] = Filled{Error: fmt.Sprintf("No plugin called %q", id)}
		for _, p := range available {
			if p.ID != id {
				continue
			}
			if p.provides(name) {
				filled[name] = Filled{Plugin: &p}
			} else {
				filled[name] = Filled{Error: p.Name + " can't fill this slot"}
			}
		}
	}
	return filled, nil
}
