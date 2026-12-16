package executor

import (
	"bytes"
	"context"
	"errors"
	"fmt"
	"os/exec"
	"path/filepath"
	"runtime"
	"time"
)

const DefaultTimeout = 30 * time.Second
const MaxTimeout = 30 * time.Second
const maxOutputBytes = 64 * 1024

var ErrNotAllowed = errors.New("command or arguments are not allowed")

type ExecutionResult struct {
	Stdout          string        `json:"stdout"`
	Stderr          string        `json:"stderr"`
	ExitCode        int           `json:"exit_code"`
	Duration        time.Duration `json:"duration_ns"`
	StdoutTruncated bool          `json:"stdout_truncated"`
	StderrTruncated bool          `json:"stderr_truncated"`
}

type Runner struct{ timeout time.Duration }

// NewRunner allows a shorter limit; zero selects the maximum default limit.
func NewRunner(timeout time.Duration) (*Runner, error) {
	if timeout == 0 {
		timeout = DefaultTimeout
	}
	if timeout < 0 || timeout > MaxTimeout {
		return nil, errors.New("timeout must be between zero and 30 seconds")
	}
	return &Runner{timeout: timeout}, nil
}

func ExecuteJob(ctx context.Context, cmdID string, args []string) (ExecutionResult, error) {
	runner, _ := NewRunner(0)
	return runner.ExecuteJob(ctx, cmdID, args)
}

func (r *Runner) ExecuteJob(ctx context.Context, cmdID string, args []string) (ExecutionResult, error) {
	if r == nil || r.timeout <= 0 || r.timeout > MaxTimeout {
		return ExecutionResult{ExitCode: -1}, errors.New("invalid runner timeout")
	}
	spec, ok := commandsForHost()[cmdID]
	if !ok || !filepath.IsAbs(spec.executable) || len(args) < spec.minimumArguments || len(args) > len(spec.argumentPatterns) {
		return ExecutionResult{ExitCode: -1}, ErrNotAllowed
	}
	for i, arg := range args {
		if !spec.argumentPatterns[i].MatchString(arg) {
			return ExecutionResult{ExitCode: -1}, ErrNotAllowed
		}
	}
	return r.run(ctx, spec, args)
}

type limitedOutput struct {
	buffer    bytes.Buffer
	truncated bool
}

func (output *limitedOutput) Write(data []byte) (int, error) {
	originalLength := len(data)
	available := maxOutputBytes - output.buffer.Len()
	if len(data) > available {
		data = data[:available]
		output.truncated = true
	}
	_, _ = output.buffer.Write(data)
	return originalLength, nil
}

func (r *Runner) run(parent context.Context, spec commandSpec, args []string) (ExecutionResult, error) {
	ctx, cancel := context.WithTimeout(parent, r.timeout)
	defer cancel()
	commandArgs := make([]string, 0, len(spec.prefix)+len(args)+len(spec.suffix))
	commandArgs = append(commandArgs, spec.prefix...)
	commandArgs = append(commandArgs, args...)
	commandArgs = append(commandArgs, spec.suffix...)
	command := exec.CommandContext(ctx, spec.executable, commandArgs...)
	command.Env = []string{"LANG=C", "LC_ALL=C"}
	if runtime.GOOS == "windows" {
		command.Env = append(command.Env, `SystemRoot=C:\Windows`)
	}
	var stdout, stderr limitedOutput
	command.Stdout, command.Stderr = &stdout, &stderr
	start := time.Now()
	err := command.Run()
	result := ExecutionResult{Stdout: stdout.buffer.String(), Stderr: stderr.buffer.String(), ExitCode: -1, Duration: time.Since(start), StdoutTruncated: stdout.truncated, StderrTruncated: stderr.truncated}
	if command.ProcessState != nil {
		result.ExitCode = command.ProcessState.ExitCode()
	}
	if ctx.Err() != nil {
		return result, ctx.Err()
	}
	if err != nil {
		return result, fmt.Errorf("execute command: %w", err)
	}
	return result, nil
}
