package terminal

import (
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"syscall"

	"golang.org/x/sys/unix"
)

func platformCommand(profile string) (string, []string, error) {
	switch profile {
	case "date":
		return fixedBinary("date", []string{"-u"})
	case "uptime":
		return fixedBinary("uptime", nil)
	case "memory":
		return fixedBinary("free", []string{"-m"})
	case "disk":
		return fixedBinary("df", []string{"-h", "-P"})
	case "echo":
		return fixedBinary("cat", nil)
	default:
		return "", nil, errors.New("command profile denied")
	}
}

func fixedBinary(name string, args []string) (string, []string, error) {
	for _, dir := range []string{"/usr/bin", "/bin"} {
		path := filepath.Join(dir, name)
		if info, err := os.Stat(path); err == nil && !info.IsDir() && info.Mode()&0111 != 0 {
			return path, args, nil
		}
	}
	return "", nil, fmt.Errorf("approved binary unavailable: %s", name)
}

func prepareIsolation(cmd *exec.Cmd) (func(), error) {
	// A delegated cgroup v2 subtree is required. Never execute without it.
	parent := "/sys/fs/cgroup/omnisight-agent"
	if _, err := os.Stat(filepath.Join(parent, "cgroup.controllers")); err != nil {
		return nil, fmt.Errorf("delegated cgroup v2 required: %w", err)
	}
	dir, err := os.MkdirTemp(parent, "terminal-")
	if err != nil {
		return nil, err
	}
	cleanupDir := func() {
		_ = os.WriteFile(filepath.Join(dir, "cgroup.kill"), []byte("1"), 0600)
		_ = os.Remove(dir)
	}
	if _, err := os.Stat(filepath.Join(dir, "cgroup.kill")); err != nil {
		_ = os.Remove(dir)
		return nil, fmt.Errorf("cgroup kill control required: %w", err)
	}
	limits := map[string]string{"memory.max": "134217728", "pids.max": "16", "cpu.max": "20000 100000"}
	for name, value := range limits {
		if err := os.WriteFile(filepath.Join(dir, name), []byte(value), 0600); err != nil {
			cleanupDir()
			return nil, fmt.Errorf("set cgroup limit: %w", err)
		}
	}
	fd, err := os.Open(dir)
	if err != nil {
		cleanupDir()
		return nil, err
	}
	cmd.SysProcAttr = &syscall.SysProcAttr{
		Cloneflags: syscall.CLONE_NEWUSER | syscall.CLONE_NEWNS | syscall.CLONE_NEWPID |
			syscall.CLONE_NEWNET | syscall.CLONE_NEWIPC | syscall.CLONE_NEWUTS,
		UidMappings:                []syscall.SysProcIDMap{{ContainerID: 0, HostID: os.Getuid(), Size: 1}},
		GidMappings:                []syscall.SysProcIDMap{{ContainerID: 0, HostID: os.Getgid(), Size: 1}},
		GidMappingsEnableSetgroups: false,
		UseCgroupFD:                true, CgroupFD: int(fd.Fd()), Pdeathsig: syscall.SIGKILL,
	}
	return func() { _ = fd.Close(); cleanupDir() }, nil
}

func attachIsolation(_ *exec.Cmd) error { return nil }

func configureIO(cmd *exec.Cmd) (*terminalIO, error) {
	master, err := os.OpenFile("/dev/ptmx", os.O_RDWR, 0)
	if err != nil {
		return nil, err
	}
	fd := int(master.Fd())
	if err := unix.IoctlSetPointerInt(fd, unix.TIOCSPTLCK, 0); err != nil {
		master.Close()
		return nil, err
	}
	index, err := unix.IoctlGetInt(fd, unix.TIOCGPTN)
	if err != nil {
		master.Close()
		return nil, err
	}
	slave, err := os.OpenFile(fmt.Sprintf("/dev/pts/%d", index), os.O_RDWR, 0)
	if err != nil {
		master.Close()
		return nil, err
	}
	cmd.Stdin, cmd.Stdout, cmd.Stderr = slave, slave, slave
	cmd.SysProcAttr.Setsid = true
	cmd.SysProcAttr.Setctty = true
	cmd.SysProcAttr.Ctty = 0
	_ = unix.IoctlSetWinsize(fd, unix.TIOCSWINSZ, &unix.Winsize{Col: 80, Row: 24})
	return &terminalIO{
		input:   master,
		outputs: []outputStream{{name: "tty", reader: master}},
		eof:     func() error { _, err := master.Write([]byte{4}); return err },
		resize: func(cols, rows uint16) error {
			return unix.IoctlSetWinsize(fd, unix.TIOCSWINSZ, &unix.Winsize{Col: cols, Row: rows})
		},
		afterStart: func() { _ = slave.Close() },
		close:      func() { _ = slave.Close(); _ = master.Close() },
	}, nil
}
