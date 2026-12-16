// Package systemd contains the service unit distributed with the agent.
package systemd

import _ "embed"

//go:embed osc-agent.service
var Unit []byte
