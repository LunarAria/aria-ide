// Package core serves the page and routes its requests to whichever plugin fills each slot.
package core

import (
	"context"
	"crypto/rand"
	"crypto/subtle"
	"encoding/hex"
	"encoding/json"
	"net/http"
	"os"
	"sync"
	"time"

	"workbench/internal/slot"
	"workbench/ui"
)

const cookieName = "workbench"

type Server struct {
	host    string // the only address we answer to, such as 127.0.0.1:5000
	slots   map[string]slot.Filled
	session string

	mu      sync.Mutex
	ticket  string // works once, to open the window
	expires time.Time

	checking sync.Mutex
}

func secret() string {
	b := make([]byte, 32)
	if _, err := rand.Read(b); err != nil {
		panic(err)
	}
	return hex.EncodeToString(b)
}

func New(host string, slots map[string]slot.Filled) *Server {
	return &Server{host: host, slots: slots, session: secret(), ticket: secret(), expires: time.Now().Add(time.Minute)}
}

// OpenURL is the address that opens the window. It stops working once used, or after a minute.
func (s *Server) OpenURL() string { return "http://" + s.host + "/open?ticket=" + s.ticket }

func same(a, b string) bool { return a != "" && subtle.ConstantTimeCompare([]byte(a), []byte(b)) == 1 }

func (s *Server) redeem(ticket string) bool {
	s.mu.Lock()
	defer s.mu.Unlock()
	if !same(ticket, s.ticket) || time.Now().After(s.expires) {
		return false
	}
	s.ticket = ""
	return true
}

func (s *Server) Handler() http.Handler {
	private := http.NewServeMux()
	private.HandleFunc("GET /{$}", file(ui.Index, "text/html; charset=utf-8"))
	private.HandleFunc("GET /app.js", file(ui.Script, "text/javascript; charset=utf-8"))
	private.HandleFunc("GET /style.css", file(ui.Style, "text/css; charset=utf-8"))
	private.HandleFunc("GET /api/status", func(w http.ResponseWriter, _ *http.Request) {
		reply(w, http.StatusOK, map[string]any{"distro": os.Getenv("WSL_DISTRO_NAME"), "slots": s.slots})
	})
	private.HandleFunc("POST /api/agent/check", s.check)

	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		h := w.Header()
		h.Set("Cache-Control", "no-store")
		h.Set("Referrer-Policy", "no-referrer")
		h.Set("X-Content-Type-Options", "nosniff")
		h.Set("Content-Security-Policy", "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'")
		if r.Host != s.host {
			reply(w, http.StatusForbidden, map[string]string{"error": "Wrong host"})
			return
		}
		if r.Method == http.MethodGet && r.URL.Path == "/open" {
			if !s.redeem(r.URL.Query().Get("ticket")) {
				reply(w, http.StatusUnauthorized, map[string]string{"error": "This link has been used or has expired. Start Workbench again."})
				return
			}
			http.SetCookie(w, &http.Cookie{Name: cookieName, Value: s.session, Path: "/", HttpOnly: true, SameSite: http.SameSiteStrictMode})
			http.Redirect(w, r, "/", http.StatusSeeOther)
			return
		}
		cookie, err := r.Cookie(cookieName)
		if err != nil || !same(cookie.Value, s.session) {
			reply(w, http.StatusUnauthorized, map[string]string{"error": "Not authorized"})
			return
		}
		// Changes must come from our own page, not another site open on this PC.
		if r.Method != http.MethodGet && r.Header.Get("Origin") != "http://"+s.host {
			reply(w, http.StatusForbidden, map[string]string{"error": "Wrong origin"})
			return
		}
		private.ServeHTTP(w, r)
	})
}

func (s *Server) check(w http.ResponseWriter, r *http.Request) {
	filled := s.slots["agent"]
	if filled.Plugin == nil {
		reply(w, http.StatusConflict, map[string]string{"error": "No agent plugin is working."})
		return
	}
	if !s.checking.TryLock() {
		reply(w, http.StatusConflict, map[string]string{"error": "A test is already running."})
		return
	}
	defer s.checking.Unlock()
	ctx, cancel := context.WithCancel(r.Context())
	defer cancel()
	reply(w, http.StatusOK, filled.Plugin.Agent.Check(ctx))
}

func file(body []byte, kind string) http.HandlerFunc {
	return func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Type", kind)
		w.Write(body)
	}
}

func reply(w http.ResponseWriter, status int, body any) {
	w.Header().Set("Content-Type", "application/json; charset=utf-8")
	w.WriteHeader(status)
	json.NewEncoder(w).Encode(body)
}
