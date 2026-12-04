package nginx

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

type fakeRunner struct {
	calls []string
	fail  string
	seen  []byte
	path  string
}

func (r *fakeRunner) Run(_ context.Context, args ...string) (string, error) {
	r.calls = append(r.calls, strings.Join(args, " "))
	r.seen, _ = os.ReadFile(r.path)
	if r.fail == strings.Join(args, " ") {
		return "nginx: invalid directive", errors.New("exit status 1")
	}
	return "", nil
}

func TestValidationFailureRestoresFileAndReportsStderr(t *testing.T) {
	dir := t.TempDir()
	enabled := t.TempDir()
	path := filepath.Join(dir, "app.conf")
	if err := os.WriteFile(path, []byte("previous"), 0600); err != nil {
		t.Fatal(err)
	}
	runner := &fakeRunner{fail: "-t", path: path}
	syncer := &Syncer{Directory: dir, EnabledDirectory: enabled, Runner: runner}
	err := syncer.Sync(context.Background(), "app.conf", []byte("candidate"))
	if err == nil || !strings.Contains(err.Error(), "nginx: invalid directive") {
		t.Fatalf("expected stderr in error, got %v", err)
	}
	got, _ := os.ReadFile(path)
	if string(got) != "previous" || string(runner.seen) != "candidate" {
		t.Fatalf("config not validated then restored: seen=%q final=%q", runner.seen, got)
	}
	if len(runner.calls) != 1 || runner.calls[0] != "-t" {
		t.Fatalf("reload should be skipped: %v", runner.calls)
	}
}

func TestSuccessfulValidationThenReload(t *testing.T) {
	dir := t.TempDir()
	enabled := t.TempDir()
	path := filepath.Join(dir, "app.conf")
	runner := &fakeRunner{path: path}
	syncer := &Syncer{Directory: dir, EnabledDirectory: enabled, Runner: runner}
	if err := syncer.Sync(context.Background(), "app.conf", []byte("candidate")); err != nil {
		t.Fatal(err)
	}
	if strings.Join(runner.calls, ",") != "-t,-s reload" {
		t.Fatalf("unexpected calls: %v", runner.calls)
	}
	got, _ := os.ReadFile(path)
	if string(got) != "candidate" {
		t.Fatalf("unexpected config: %q", got)
	}
}

func TestRejectsTraversalAndSymlink(t *testing.T) {
	dir := t.TempDir()
	syncer := &Syncer{Directory: dir, EnabledDirectory: t.TempDir(), Runner: &fakeRunner{}}
	if err := syncer.Sync(context.Background(), "../outside.conf", []byte("x")); err == nil {
		t.Fatal("traversal accepted")
	}
	outside := filepath.Join(t.TempDir(), "outside.conf")
	if err := os.WriteFile(outside, []byte("untouched"), 0600); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(outside, filepath.Join(dir, "app.conf")); err != nil {
		t.Skipf("symlink unavailable: %v", err)
	}
	if err := syncer.Sync(context.Background(), "app.conf", []byte("candidate")); err == nil {
		t.Fatal("symlink accepted")
	}
	got, _ := os.ReadFile(outside)
	if string(got) != "untouched" {
		t.Fatalf("outside file modified: %q", got)
	}
}
