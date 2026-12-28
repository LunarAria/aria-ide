// Package ui holds the page, built into the program so no loose files are served.
package ui

import _ "embed"

//go:embed static/index.html
var Index []byte

//go:embed static/app.js
var Script []byte

//go:embed static/style.css
var Style []byte
