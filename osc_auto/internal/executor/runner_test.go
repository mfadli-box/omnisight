package executor

import (
	"context"
	"errors"
	"fmt"
	"os"
	"runtime"
	"strings"
	"testing"
	"time"
)

func TestRejectsInjection(t *testing.T) {
	payloads := []string{"system_status; rm -rf /", "$(whoami)", "system_status | cat", "system_status && id", "`id`", "missing"}
	for _, id := range payloads {
		t.Run(id, func(t *testing.T) {
			_, err := ExecuteJob(context.Background(), id, nil)
			if !errors.Is(err, ErrNotAllowed) {
				t.Fatalf("command %q accepted: %v", id, err)
			}
		})
	}
	if runtime.GOOS != "linux" {
		return
	}
	for _, arg := range []string{";", "&&", "|", "$(whoami)", "`id`", "-h;id", "/etc", "-h\n"} {
		t.Run("argument_"+arg, func(t *testing.T) {
			_, err := ExecuteJob(context.Background(), "disk_cleanup_check", []string{arg})
			if !errors.Is(err, ErrNotAllowed) {
				t.Fatalf("argument %q accepted: %v", arg, err)
			}
		})
	}
	if _, err := ExecuteJob(context.Background(), "system_status", []string{"-h"}); !errors.Is(err, ErrNotAllowed) {
		t.Fatal("unexpected argument accepted")
	}
	if _, err := ExecuteJob(context.Background(), "disk_cleanup_check", []string{"-h", "-h"}); !errors.Is(err, ErrNotAllowed) {
		t.Fatal("extra argument accepted")
	}
}

func TestAllowedDiagnostics(t *testing.T) {
	if runtime.GOOS != "linux" {
		t.Skip("Linux diagnostic paths")
	}
	for _, tc := range []struct {
		id   string
		args []string
	}{{"system_status", nil}, {"disk_cleanup_check", nil}, {"disk_cleanup_check", []string{"-h"}}} {
		result, err := ExecuteJob(context.Background(), tc.id, tc.args)
		if err != nil {
			t.Fatalf("%s failed: %v", tc.id, err)
		}
		if result.ExitCode != 0 || result.Stdout == "" || result.Duration <= 0 {
			t.Fatalf("invalid result: %+v", result)
		}
	}
}

func TestRunnerTimeoutAndResult(t *testing.T) {
	executable, err := os.Executable()
	if err != nil {
		t.Fatal(err)
	}
	short, err := NewRunner(100 * time.Millisecond)
	if err != nil {
		t.Fatal(err)
	}
	result, err := short.run(context.Background(), commandSpec{executable: executable, prefix: []string{"-test.run=^TestExecutorHelper$", "--", "sleep"}}, nil)
	if !errors.Is(err, context.DeadlineExceeded) || result.Duration > 5*time.Second || result.ExitCode == 0 {
		t.Fatalf("timeout failed: %+v %v", result, err)
	}
	runner, _ := NewRunner(2 * time.Second)
	result, err = runner.run(context.Background(), commandSpec{executable: executable, prefix: []string{"-test.run=^TestExecutorHelper$", "--", "output"}}, nil)
	if err == nil || result.ExitCode != 7 || result.Stdout != "fixture stdout" || result.Stderr != "fixture stderr" {
		t.Fatalf("exit result: %+v %v", result, err)
	}
	if _, err := NewRunner(MaxTimeout + time.Second); err == nil {
		t.Fatal("excessive timeout accepted")
	}
	if _, err := NewRunner(-time.Second); err == nil {
		t.Fatal("negative timeout accepted")
	}
}

func TestLimitedOutput(t *testing.T) {
	var output limitedOutput
	input := strings.Repeat("x", maxOutputBytes+10)
	n, err := output.Write([]byte(input))
	if err != nil || n != len(input) || output.buffer.Len() != maxOutputBytes || !output.truncated {
		t.Fatal("output limit not enforced")
	}
}

func TestExecutorHelper(t *testing.T) {
	if len(os.Args) < 2 {
		return
	}
	switch os.Args[len(os.Args)-1] {
	case "sleep":
		time.Sleep(10 * time.Second)
	case "output":
		fmt.Fprint(os.Stdout, "fixture stdout")
		fmt.Fprint(os.Stderr, "fixture stderr")
		os.Exit(7)
	}
}
