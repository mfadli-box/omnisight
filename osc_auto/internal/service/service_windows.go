//go:build windows

package service

import (
	"context"
	"fmt"
	"os"
	"os/signal"
	"time"

	"golang.org/x/sys/windows/svc"
	"golang.org/x/sys/windows/svc/mgr"
)

type adapter struct{}

func New() ServiceAdapter { return adapter{} }

type handler struct{ work Work }

func (h handler) Execute(_ []string, requests <-chan svc.ChangeRequest, changes chan<- svc.Status) (bool, uint32) {
	changes <- svc.Status{State: svc.StartPending}
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	done := make(chan error, 1)
	ready := make(chan struct{}, 1)
	go func() {
		done <- h.work(ctx, func() {
			select {
			case ready <- struct{}{}:
			default:
			}
		})
	}()
	status := svc.Status{State: svc.StartPending}
	for {
		select {
		case <-ready:
			status = svc.Status{State: svc.Running, Accepts: svc.AcceptStop | svc.AcceptShutdown}
			changes <- status
		case err := <-done:
			if err != nil {
				return false, 1
			}
			return false, 0
		case request := <-requests:
			switch request.Cmd {
			case svc.Interrogate:
				changes <- status
			case svc.Stop, svc.Shutdown:
				changes <- svc.Status{State: svc.StopPending, WaitHint: 5000}
				cancel()
				select {
				case <-done:
					return false, 0
				case <-time.After(5 * time.Second):
					return false, 1
				}
			}
		}
	}
}
func (adapter) Run(work Work) error {
	isService, err := svc.IsWindowsService()
	if err != nil {
		return err
	}
	if isService {
		return svc.Run(Name, handler{work: work})
	}
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt)
	defer stop()
	return work(ctx, func() {})
}
func waitState(service *mgr.Service, target svc.State) error {
	deadline := time.Now().Add(30 * time.Second)
	for {
		state, err := service.Query()
		if err != nil {
			return err
		}
		if state.State == target {
			return nil
		}
		if time.Now().After(deadline) || (target == svc.Running && state.State == svc.Stopped) {
			return fmt.Errorf("expected service state %d, got %d (exit %d)", target, state.State, state.Win32ExitCode)
		}
		time.Sleep(200 * time.Millisecond)
	}
}

func (adapter) Control(action string) error {
	manager, err := mgr.Connect()
	if err != nil {
		return err
	}
	defer manager.Disconnect()
	if action == "install" {
		executable, err := os.Executable()
		if err != nil {
			return err
		}
		service, err := manager.CreateService(Name, executable, mgr.Config{ServiceStartName: `NT AUTHORITY\LocalService`, DisplayName: Name, StartType: mgr.StartAutomatic, Description: "North Axis telemetry agent"})
		if err != nil {
			return err
		}
		return service.Close()
	}
	service, err := manager.OpenService(Name)
	if err != nil {
		return err
	}
	defer service.Close()
	switch action {
	case "stop", "restart":
		state, err := service.Query()
		if err != nil {
			return err
		}
		if state.State != svc.Stopped && state.State != svc.StopPending {
			if _, err := service.Control(svc.Stop); err != nil {
				return err
			}
		}
		if err := waitState(service, svc.Stopped); err != nil || action == "stop" {
			return err
		}
		fallthrough
	case "start":
		if err := service.Start(); err != nil {
			return err
		}
		return waitState(service, svc.Running)
	case "status":
		state, err := service.Query()
		if err == nil {
			fmt.Printf("service state: %d\n", state.State)
		}
		return err
	case "uninstall":
		state, err := service.Query()
		if err != nil {
			return err
		}
		if state.State != svc.Stopped {
			return fmt.Errorf("stop service before uninstall")
		}
		return service.Delete()
	default:
		return fmt.Errorf("unknown service action")
	}
}

func RuntimeMode() string {
	if running, err := svc.IsWindowsService(); err == nil && running {
		return "windows_service"
	}
	return "process"
}
