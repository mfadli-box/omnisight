package terminal

import (
	"context"
	"os"
	"os/exec"
	"strings"
	"syscall"
	"testing"
	"time"
)

func TestLinuxPTYStreamsInputAndResizes(t *testing.T) {
	if _, err := os.Stat("/dev/ptmx"); err != nil {
		t.Skip("pseudo terminal unavailable")
	}
	ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
	defer cancel()
	cmd := exec.CommandContext(ctx, "/bin/cat")
	cmd.SysProcAttr = &syscall.SysProcAttr{}
	terminal, err := configureIO(cmd)
	if err != nil {
		t.Fatal(err)
	}
	defer terminal.close()
	if err := cmd.Start(); err != nil {
		t.Fatal(err)
	}
	terminal.afterStart()
	defer func() { _ = cmd.Process.Kill(); _ = cmd.Wait() }()
	if err := terminal.resize(100, 40); err != nil {
		t.Fatal(err)
	}
	if _, err := terminal.input.Write([]byte("terminal-probe\n")); err != nil {
		t.Fatal(err)
	}
	output := make(chan string, 1)
	go func() {
		buf := make([]byte, 256)
		n, _ := terminal.outputs[0].reader.Read(buf)
		output <- string(buf[:n])
	}()
	select {
	case got := <-output:
		if !strings.Contains(got, "terminal-probe") {
			t.Fatalf("PTY output missing input: %q", got)
		}
	case <-ctx.Done():
		t.Fatal("PTY output timed out")
	}
}
