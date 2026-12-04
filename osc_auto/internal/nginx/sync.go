package nginx

import (
	"context"
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"runtime"
	"sync"
	"time"
)

const defaultDirectory = "/etc/nginx/sites-available"
const defaultEnabledDirectory = "/etc/nginx/sites-enabled"

var fileName = regexp.MustCompile(`^[a-z0-9][a-z0-9.-]{0,126}\.conf$`)

// Runner only accepts the two fixed Nginx operations used by Sync.
type Runner interface {
	Run(context.Context, ...string) (string, error)
}

type commandRunner struct{ binary string }

type limitedOutput struct{ data []byte }

func (w *limitedOutput) Write(p []byte) (int, error) {
	remaining := 16*1024 - len(w.data)
	if remaining > 0 {
		w.data = append(w.data, p[:min(len(p), remaining)]...)
	}
	return len(p), nil
}

func (r commandRunner) Run(ctx context.Context, args ...string) (string, error) {
	if !((len(args) == 1 && args[0] == "-t") ||
		(len(args) == 2 && args[0] == "-s" && args[1] == "reload")) {
		return "", errors.New("unsupported nginx command")
	}
	ctx, cancel := context.WithTimeout(ctx, 10*time.Second)
	defer cancel()
	binary := r.binary
	if binary == "" {
		binary = "/usr/sbin/nginx"
	}
	cmd := exec.CommandContext(ctx, binary, args...)
	var output limitedOutput
	cmd.Stdout, cmd.Stderr = &output, &output
	err := cmd.Run()
	return string(output.data), err
}

// Syncer applies one backend-generated configuration and restores the previous
// file if validation or reload fails. One Syncer must own the target directory.
type Syncer struct {
	Directory        string
	EnabledDirectory string
	Binary           string
	Runner           Runner
	mu               sync.Mutex
}

func (s *Syncer) Sync(ctx context.Context, name string, content []byte) error {
	if !fileName.MatchString(name) || name == ".conf" || len(content) == 0 || len(content) > 1<<20 {
		return errors.New("invalid nginx configuration name or size")
	}
	if s.Runner == nil && s.Binary != "" && (!filepath.IsAbs(s.Binary) ||
		(runtime.GOOS == "windows" && filepath.Base(s.Binary) != "nginx.exe") ||
		(runtime.GOOS != "windows" && filepath.Base(s.Binary) != "nginx")) {
		return errors.New("nginx binary must be an absolute nginx executable path")
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	directory := s.Directory
	if directory == "" {
		directory = defaultDirectory
	}
	info, err := os.Lstat(directory)
	if err != nil || !info.IsDir() || info.Mode()&os.ModeSymlink != 0 {
		return errors.New("nginx configuration directory is unavailable")
	}
	path := filepath.Join(directory, name)
	enabledDirectory := s.EnabledDirectory
	if enabledDirectory == "" && runtime.GOOS != "windows" {
		enabledDirectory = defaultEnabledDirectory
	}
	link := ""
	linkExists := false
	if enabledDirectory != "" {
		linkInfo, linkErr := os.Lstat(enabledDirectory)
		if linkErr != nil || !linkInfo.IsDir() || linkInfo.Mode()&os.ModeSymlink != 0 {
			return errors.New("nginx enabled directory is unavailable")
		}
		link = filepath.Join(enabledDirectory, name)
		if linkInfo, linkErr = os.Lstat(link); linkErr == nil {
			if linkInfo.Mode()&os.ModeSymlink == 0 {
				return errors.New("nginx enabled target is not a symlink")
			}
			target, err := os.Readlink(link)
			if err != nil || target != path {
				return errors.New("nginx enabled target points elsewhere")
			}
			linkExists = true
		} else if !errors.Is(linkErr, os.ErrNotExist) {
			return fmt.Errorf("inspect nginx enabled target: %w", linkErr)
		}
	}
	var previous []byte
	existed := false
	if info, err = os.Lstat(path); err == nil {
		if !info.Mode().IsRegular() {
			return errors.New("nginx configuration target is not a regular file")
		}
		previous, err = os.ReadFile(path)
		if err != nil {
			return fmt.Errorf("read previous nginx configuration: %w", err)
		}
		existed = true
	} else if !errors.Is(err, os.ErrNotExist) {
		return fmt.Errorf("inspect nginx configuration: %w", err)
	}
	if err := install(path, content); err != nil {
		return fmt.Errorf("install nginx configuration: %w", err)
	}
	if link != "" && !linkExists {
		if err := os.Symlink(path, link); err != nil {
			var rollback error
			if existed {
				rollback = install(path, previous)
			} else {
				rollback = os.Remove(path)
			}
			return fmt.Errorf("enable nginx configuration: %w", errors.Join(err, rollback))
		}
	}
	runner := s.Runner
	if runner == nil {
		runner = commandRunner{binary: s.Binary}
	}
	output, err := runner.Run(ctx, "-t")
	if err == nil {
		output, err = runner.Run(ctx, "-s", "reload")
	}
	if err == nil {
		return nil
	}
	var rollback error
	if existed {
		rollback = install(path, previous)
	} else {
		rollback = os.Remove(path)
	}
	if link != "" && !linkExists {
		rollback = errors.Join(rollback, os.Remove(link))
	}
	if rollback != nil {
		return fmt.Errorf("nginx command failed: %s; rollback failed: %w", output, rollback)
	}
	return fmt.Errorf("nginx command failed: %s: %w", output, err)
}

func install(path string, content []byte) error {
	file, err := os.CreateTemp(filepath.Dir(path), ".omnisight-*.conf")
	if err != nil {
		return err
	}
	defer os.Remove(file.Name())
	defer file.Close()
	if err := file.Chmod(0640); err != nil {
		return err
	}
	if _, err := file.Write(content); err != nil {
		return err
	}
	if err := file.Sync(); err != nil {
		return err
	}
	if err := file.Close(); err != nil {
		return err
	}
	if err := os.Rename(file.Name(), path); err != nil {
		return err
	}
	return nil
}
