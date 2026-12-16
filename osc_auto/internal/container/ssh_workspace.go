//go:build linux

package container

import (
	"crypto/subtle"
	"encoding/json"
	"errors"
	"io"
	"net"
	"sync"
	"time"

	"golang.org/x/crypto/ssh"
)

type workspaceBootstrap struct {
	Protocol       string `json:"protocol"`
	SSHHostKey     string `json:"ssh_host_key"`
	RDPCertificate string `json:"rdp_certificate"`
	BrowserOrigin  string `json:"browser_origin"`
	Credential     *struct {
		Username string `json:"username"`
		Password string `json:"password"`
	} `json:"credential"`
}

// RunWorkspace is the entrypoint for the approved session images.
func RunWorkspace() error {
	control, err := net.DialTimeout("unix", workspacePath+"/control.sock", 5*time.Second)
	if err != nil {
		return err
	}
	defer control.Close()
	_ = control.SetDeadline(time.Now().Add(22 * time.Second))
	kind, data, err := readFrame(control)
	if err != nil || kind != 0 {
		return errors.New("invalid bootstrap")
	}
	var config workspaceBootstrap
	err = json.Unmarshal(data, &config)
	clear(data)
	if err != nil {
		return errors.New("invalid bootstrap data")
	}
	switch config.Protocol {
	case "browser":
		if config.Credential != nil {
			return errors.New("browser credential injection requires a separate identity provider")
		}
		return runBrowser(control, config.BrowserOrigin)
	case "ssh", "rdp":
		if config.Credential == nil || config.Credential.Username == "" || config.Credential.Password == "" {
			return errors.New("incomplete workspace credentials")
		}
		if config.Protocol == "rdp" {
			return runRDP(control, config)
		}
		return runSSH(control, config)
	default:
		return errors.New("unsupported workspace")
	}
}

func runSSH(control net.Conn, config workspaceBootstrap) error {
	target, err := net.DialTimeout("unix", workspacePath+"/target.sock", 5*time.Second)
	if err != nil {
		return err
	}
	defer target.Close()
	_ = target.SetDeadline(time.Now().Add(15 * time.Second))
	cfg := &ssh.ClientConfig{
		User: config.Credential.Username,
		Auth: []ssh.AuthMethod{ssh.Password(config.Credential.Password)},
		HostKeyCallback: func(_ string, _ net.Addr, key ssh.PublicKey) error {
			if subtle.ConstantTimeCompare([]byte(ssh.FingerprintSHA256(key)), []byte(config.SSHHostKey)) != 1 {
				return errors.New("SSH host key mismatch")
			}
			return nil
		},
	}
	peer, channels, requests, err := ssh.NewClientConn(target, "approved-target", cfg)
	cfg.Auth = nil
	config.Credential.Password = ""
	if err != nil {
		return err
	}
	_ = target.SetDeadline(time.Time{})
	client := ssh.NewClient(peer, channels, requests)
	defer client.Close()
	session, err := client.NewSession()
	if err != nil {
		return err
	}
	defer session.Close()
	input, err := session.StdinPipe()
	if err != nil {
		return err
	}
	defer input.Close()
	if err := session.RequestPty("xterm-256color", 30, 100, ssh.TerminalModes{ssh.ECHO: 1}); err != nil {
		return err
	}
	stdout, err := session.StdoutPipe()
	if err != nil {
		return err
	}
	stderr, err := session.StderrPipe()
	if err != nil {
		return err
	}
	if err := session.Shell(); err != nil {
		return err
	}
	if err := writeFrame(control, 0, []byte("ready")); err != nil {
		return err
	}
	output := &terminalOutput{connection: control}
	_ = control.SetDeadline(time.Time{})
	go func() { _, _ = io.Copy(output, stdout) }()
	go func() { _, _ = io.Copy(output, stderr) }()
	go func() {
		defer input.Close()
		for {
			kind, data, err := readFrame(control)
			if err != nil || (kind != 1 && kind != 2) {
				return
			}
			if _, err = input.Write(data); err != nil {
				return
			}
		}
	}()
	return session.Wait()
}

type terminalOutput struct {
	connection net.Conn
	mu         sync.Mutex
}

func (o *terminalOutput) Write(data []byte) (int, error) {
	o.mu.Lock()
	defer o.mu.Unlock()
	if err := writeFrame(o.connection, 2, data); err != nil {
		return 0, err
	}
	return len(data), nil
}
