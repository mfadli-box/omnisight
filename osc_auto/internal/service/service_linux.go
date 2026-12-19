//go:build linux

package service

import (
	"context"
	"fmt"
	"io"
	"net"
	"os"
	"os/exec"
	"os/signal"
	"path/filepath"
	"strings"
	"syscall"

	"omnisight/osc_auto/packaging/systemd"
)

const unitPath = "/etc/systemd/system/osc-agent.service"
const binaryPath = "/usr/local/bin/osc-agent"

type adapter struct{}

func New() ServiceAdapter { return adapter{} }

func notify(state string) error {
	socket := os.Getenv("NOTIFY_SOCKET")
	if socket == "" {
		return nil
	}
	if strings.HasPrefix(socket, "@") {
		socket = "\x00" + socket[1:]
	}
	conn, err := net.DialUnix("unixgram", nil, &net.UnixAddr{Name: socket, Net: "unixgram"})
	if err != nil {
		return err
	}
	defer conn.Close()
	_, err = conn.Write([]byte(state))
	return err
}

func (adapter) Run(work Work) error {
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM, syscall.SIGHUP)
	defer stop()
	defer func() { _ = notify("STOPPING=1") }()
	var notifyErr error
	err := work(ctx, func() {
		notifyErr = notify("READY=1")
		if notifyErr != nil {
			stop()
		}
	})
	if notifyErr != nil {
		return fmt.Errorf("systemd notification: %w", notifyErr)
	}
	return err
}

func systemctl(args ...string) error {
	cmd := exec.Command("/usr/bin/systemctl", args...)
	cmd.Stdin, cmd.Stdout, cmd.Stderr = os.Stdin, os.Stdout, os.Stderr
	return cmd.Run()
}

func install() error {
	source, err := os.Executable()
	if err != nil {
		return err
	}
	source, err = filepath.EvalSymlinks(source)
	if err != nil {
		return err
	}
	if _, err := os.Lstat(unitPath); err == nil {
		return fmt.Errorf("service unit already exists: %s", unitPath)
	} else if !os.IsNotExist(err) {
		return err
	}
	installedBinary := false
	if source != binaryPath {
		input, err := os.Open(source)
		if err != nil {
			return err
		}
		defer input.Close()
		output, err := os.OpenFile(binaryPath, os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0755)
		if err != nil {
			return fmt.Errorf("install binary: %w", err)
		}
		_, copyErr := io.Copy(output, input)
		if copyErr == nil {
			copyErr = output.Chmod(0755)
		}
		closeErr := output.Close()
		if copyErr != nil || closeErr != nil {
			_ = os.Remove(binaryPath)
			if copyErr != nil {
				return copyErr
			}
			return closeErr
		}
		installedBinary = true
	}
	unit, err := os.OpenFile(unitPath, os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0644)
	if err != nil {
		if installedBinary {
			_ = os.Remove(binaryPath)
		}
		return err
	}
	_, writeErr := unit.Write(systemd.Unit)
	closeErr := unit.Close()
	if writeErr != nil || closeErr != nil {
		_ = os.Remove(unitPath)
		if installedBinary {
			_ = os.Remove(binaryPath)
		}
		if writeErr != nil {
			return writeErr
		}
		return closeErr
	}
	if err := systemctl("daemon-reload"); err != nil {
		_ = os.Remove(unitPath)
		if installedBinary {
			_ = os.Remove(binaryPath)
		}
		return err
	}
	if err := systemctl("enable", "osc-agent.service"); err != nil {
		_ = os.Remove(unitPath)
		if installedBinary {
			_ = os.Remove(binaryPath)
		}
		_ = systemctl("daemon-reload")
		return err
	}
	return nil
}

func (adapter) Control(action string) error {
	switch action {
	case "install":
		return install()
	case "uninstall":
		if err := systemctl("disable", "--now", "osc-agent.service"); err != nil {
			return err
		}
		if err := os.Remove(unitPath); err != nil {
			return err
		}
		return systemctl("daemon-reload")
	case "start", "restart", "stop", "status":
		return systemctl(action, "osc-agent.service")
	default:
		return fmt.Errorf("unknown service action")
	}
}

func RuntimeMode() string {
	if os.Getenv("NOTIFY_SOCKET") != "" {
		return "systemd"
	}
	if _, err := os.Stat("/.dockerenv"); err == nil {
		return "container"
	}
	return "process"
}
