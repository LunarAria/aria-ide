package core

import (
	"context"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"workbench/internal/slot"
)

type other struct{}

func (other) Check(context.Context) slot.CheckResult { return slot.CheckResult{OK: true, Reply: "hi"} }

func TestAccessAndSwap(t *testing.T) {
	// A different agent fills the slot, with no change to the core.
	slots, err := slot.Fill(map[string]string{"agent": "other", "tasks": "missing", "editor": "other"}, []slot.Plugin{{ID: "other", Name: "Other", Agent: other{}}})
	if err != nil || slots["agent"].Plugin == nil || slots["tasks"].Error == "" || slots["editor"].Error == "" {
		t.Fatalf("%v %+v", err, slots)
	}
	if _, err := slot.Fill(map[string]string{"typo": "x"}, nil); err == nil {
		t.Fatal("an unknown slot was accepted")
	}

	s := New("127.0.0.1:5000", slots)
	call := func(method, path, host, cookie, origin string) *httptest.ResponseRecorder {
		r := httptest.NewRequest(method, path, nil)
		r.Host = host
		if cookie != "" {
			r.AddCookie(&http.Cookie{Name: cookieName, Value: cookie})
		}
		if origin != "" {
			r.Header.Set("Origin", origin)
		}
		w := httptest.NewRecorder()
		s.Handler().ServeHTTP(w, r)
		return w
	}
	expect := func(name string, w *httptest.ResponseRecorder, status int) {
		t.Helper()
		if w.Code != status {
			t.Errorf("%s: got %d, want %d", name, w.Code, status)
		}
	}
	const host, own = "127.0.0.1:5000", "http://127.0.0.1:5000"
	expect("no cookie", call("GET", "/", host, "", ""), 401)
	expect("wrong cookie", call("GET", "/api/status", host, "nope", ""), 401)
	expect("wrong ticket", call("GET", "/open?ticket=nope", host, "", ""), 401)
	expect("empty ticket", call("GET", "/open", host, "", ""), 401)
	open := strings.TrimPrefix(s.OpenURL(), own)
	expect("wrong host", call("GET", open, "evil.example", "", ""), 403)
	first := call("GET", open, host, "", "")
	expect("ticket", first, 303)
	expect("ticket reuse", call("GET", open, host, "", ""), 401)
	c := first.Result().Cookies()[0]
	if !c.HttpOnly || c.SameSite != http.SameSiteStrictMode {
		t.Error("the cookie is too open")
	}
	expect("page", call("GET", "/", host, c.Value, ""), 200)
	expect("unknown page", call("GET", "/go.mod", host, c.Value, ""), 404)
	expect("no origin", call("POST", "/api/agent/check", host, c.Value, ""), 403)
	expect("other origin", call("POST", "/api/agent/check", host, c.Value, "http://127.0.0.1:9"), 403)
	if w := call("POST", "/api/agent/check", host, c.Value, own); w.Code != 200 || !strings.Contains(w.Body.String(), `"reply":"hi"`) {
		t.Errorf("check: %d %s", w.Code, w.Body)
	}

	late := New(host, slots)
	late.expires = time.Now().Add(-time.Second)
	if late.redeem(late.ticket) {
		t.Error("an expired ticket worked")
	}
}
