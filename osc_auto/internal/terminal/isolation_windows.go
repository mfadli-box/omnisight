package terminal

import (
	"errors"
	"os/exec"
	"sync"
	"syscall"
	"unsafe"

	"golang.org/x/sys/windows"
)

var jobs sync.Map // process IDs to job handles; cleaned with session closure

func platformCommand(profile string) (string, []string, error) {
	switch profile {
	case "host":
		return `C:\Windows\System32\hostname.exe`, nil, nil
	case "network":
		return `C:\Windows\System32\ipconfig.exe`, nil, nil
	default:
		return "", nil, errors.New("command profile denied")
	}
}

func prepareIsolation(cmd *exec.Cmd) (func(), error) {
	job, err := windows.CreateJobObject(nil, nil)
	if err != nil {
		return nil, err
	}
	info := windows.JOBOBJECT_EXTENDED_LIMIT_INFORMATION{}
	info.BasicLimitInformation.LimitFlags = windows.JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE |
		windows.JOB_OBJECT_LIMIT_PROCESS_MEMORY | windows.JOB_OBJECT_LIMIT_ACTIVE_PROCESS
	info.ProcessMemoryLimit = 128 << 20
	info.BasicLimitInformation.ActiveProcessLimit = 16
	_, err = windows.SetInformationJobObject(job, windows.JobObjectExtendedLimitInformation,
		uintptr(unsafe.Pointer(&info)), uint32(unsafe.Sizeof(info)))
	if err != nil {
		windows.CloseHandle(job)
		return nil, err
	}
	jobs.Store(cmd, job)
	cmd.SysProcAttr = &syscall.SysProcAttr{CreationFlags: windows.CREATE_SUSPENDED}
	return func() { jobs.Delete(cmd); windows.CloseHandle(job) }, nil
}

func attachIsolation(cmd *exec.Cmd) error {
	v, ok := jobs.Load(cmd)
	if !ok {
		return errors.New("job object unavailable")
	}
	process, err := windows.OpenProcess(windows.PROCESS_SET_QUOTA|windows.PROCESS_TERMINATE, false, uint32(cmd.Process.Pid))
	if err != nil {
		return err
	}
	defer windows.CloseHandle(process)
	if err := windows.AssignProcessToJobObject(v.(windows.Handle), process); err != nil {
		return err
	}
	snapshot, err := windows.CreateToolhelp32Snapshot(windows.TH32CS_SNAPTHREAD, 0)
	if err != nil {
		return err
	}
	defer windows.CloseHandle(snapshot)
	entry := windows.ThreadEntry32{Size: uint32(unsafe.Sizeof(windows.ThreadEntry32{}))}
	if err := windows.Thread32First(snapshot, &entry); err != nil {
		return err
	}
	for {
		if entry.OwnerProcessID == uint32(cmd.Process.Pid) {
			thread, err := windows.OpenThread(windows.THREAD_SUSPEND_RESUME, false, entry.ThreadID)
			if err != nil {
				return err
			}
			_, err = windows.ResumeThread(thread)
			windows.CloseHandle(thread)
			return err
		}
		if err := windows.Thread32Next(snapshot, &entry); err != nil {
			return errors.New("suspended process thread not found")
		}
	}
}

func configureIO(cmd *exec.Cmd) (*terminalIO, error) {
	stdin, err := cmd.StdinPipe()
	if err != nil {
		return nil, err
	}
	stdout, err := cmd.StdoutPipe()
	if err != nil {
		return nil, err
	}
	stderr, err := cmd.StderrPipe()
	if err != nil {
		return nil, err
	}
	return &terminalIO{
		input:      stdin,
		outputs:    []outputStream{{name: "stdout", reader: stdout}, {name: "stderr", reader: stderr}},
		eof:        stdin.Close,
		resize:     func(uint16, uint16) error { return nil },
		afterStart: func() {},
		close:      func() { _ = stdin.Close(); _ = stdout.Close(); _ = stderr.Close() },
	}, nil
}
