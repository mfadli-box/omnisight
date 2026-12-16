//go:build linux

package container

import (
	"bufio"
	"bytes"
	"context"
	"encoding/binary"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/netip"
	"net/url"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"sync"
	"time"

	"golang.org/x/sys/unix"
)

const (
	workspacePath = "/run/omnisight-pam"
	ownerLabel    = "com.omnisight.pam.owner"
	maxFrame      = 64 * 1024
	maxSessions   = 32
)

var (
	uuidPattern  = regexp.MustCompile(`^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$`)
	imagePattern = regexp.MustCompile(`^([a-z0-9][a-z0-9./:_-]*@)?sha256:[a-f0-9]{64}$`)
)

type Config struct {
	Socket             string            `json:"socket"`
	BrowserSeccompFile string            `json:"browser_seccomp_file,omitempty"`
	DockerSocket       string            `json:"docker_socket"`
	WorkspaceDir       string            `json:"workspace_dir"`
	Owner              string            `json:"owner"`
	IdleSeconds        int               `json:"idle_seconds"`
	Images             map[string]string `json:"images"`
	Targets            []Target          `json:"targets"`
}

type Target struct {
	Company        string     `json:"company_id"`
	Protocol       string     `json:"protocol"`
	IP             netip.Addr `json:"host_ip"`
	Port           uint16     `json:"port"`
	SSHHostKey     string     `json:"ssh_host_key,omitempty"`
	RDPCertificate string     `json:"rdp_certificate,omitempty"`
	BrowserOrigin  string     `json:"browser_origin,omitempty"`
}

type startRequest struct {
	Company    string          `json:"company_id"`
	ID         string          `json:"session_id"`
	Protocol   string          `json:"protocol"`
	IP         netip.Addr      `json:"host_ip"`
	Port       uint16          `json:"port"`
	Credential json.RawMessage `json:"credential"`
}

type targetKey struct {
	company, protocol string
	address           netip.AddrPort
}

type docker struct{ client *http.Client }

func (d docker) call(ctx context.Context, method, path string, input, output any) error {
	var body io.Reader
	if input != nil {
		raw, err := json.Marshal(input)
		if err != nil {
			return err
		}
		body = bytes.NewReader(raw)
	}
	req, err := http.NewRequestWithContext(ctx, method, "http://engine"+path, body)
	if err != nil {
		return err
	}
	req.Header.Set("Content-Type", "application/json")
	res, err := d.client.Do(req)
	if err != nil {
		return err
	}
	defer res.Body.Close()
	if method == http.MethodDelete && res.StatusCode == http.StatusNotFound {
		return nil
	}
	if res.StatusCode < 200 || res.StatusCode >= 300 {
		return fmt.Errorf("Docker operation rejected: HTTP %d", res.StatusCode)
	}
	if output == nil {
		return nil
	}
	return json.NewDecoder(io.LimitReader(res.Body, 1024*1024)).Decode(output)
}

type session struct {
	protocol string
	cancel   context.CancelFunc
	ctx      context.Context
	adapter  net.Conn
	attached bool
}

type orchestrator struct {
	browserSeccomp string
	config         Config
	docker         docker
	targets        map[targetKey]Target
	root           context.Context
	mu             sync.Mutex
	sessions       map[string]*session
	done           sync.WaitGroup
}

func Run(ctx context.Context, config Config) error {
	if !filepath.IsAbs(config.Socket) || !filepath.IsAbs(config.DockerSocket) ||
		!filepath.IsAbs(config.WorkspaceDir) || !uuidPattern.MatchString(config.Owner) ||
		config.IdleSeconds < 10 || config.IdleSeconds > 900 || len(config.Images) == 0 {
		return errors.New("invalid PAM orchestrator configuration")
	}
	cleanRoot := filepath.Clean(config.WorkspaceDir)
	if cleanRoot == "/" || cleanRoot != config.WorkspaceDir {
		return errors.New("invalid PAM workspace directory")
	}
	for protocol, image := range config.Images {
		if !validProtocol(protocol) || !imagePattern.MatchString(image) {
			return errors.New("PAM images require an approved protocol and image digest")
		}
	}
	browserSeccomp, err := loadBrowserSeccomp(config.BrowserSeccompFile)
	if err != nil {
		return err
	}
	o := &orchestrator{browserSeccomp: browserSeccomp, config: config, root: ctx, sessions: map[string]*session{}, targets: map[targetKey]Target{}}
	for _, target := range config.Targets {
		address := target.IP.Unmap()
		key := targetKey{target.Company, target.Protocol, netip.AddrPortFrom(address, target.Port)}
		if !uuidPattern.MatchString(target.Company) || !validTarget(address, target.Port) ||
			config.Images[target.Protocol] == "" || (target.Protocol == "ssh" && target.SSHHostKey == "") ||
			(target.Protocol == "rdp" && !rdpFingerprint.MatchString(target.RDPCertificate)) ||
			(target.Protocol == "browser" && !validBrowserOrigin(target.BrowserOrigin, target.Port)) {
			return errors.New("invalid PAM target")
		}
		if _, exists := o.targets[key]; exists {
			return errors.New("duplicate PAM target")
		}
		o.targets[key] = target
	}
	if err := os.MkdirAll(cleanRoot, 0700); err != nil {
		return err
	}
	if info, err := os.Lstat(cleanRoot); err != nil || !info.IsDir() || info.Mode().Perm() != 0700 {
		return errors.New("PAM workspace root must be a private directory")
	}
	// A separate ownership lock prevents two processes from sweeping each other's sessions.
	lock, err := os.OpenFile(filepath.Join(cleanRoot, ".owner"), os.O_CREATE|os.O_RDWR, 0600)
	if err != nil {
		return err
	}
	defer lock.Close()
	if err := unix.Flock(int(lock.Fd()), unix.LOCK_EX|unix.LOCK_NB); err != nil {
		return err
	}
	o.docker.client = &http.Client{
		Timeout: 12 * time.Second,
		Transport: &http.Transport{DialContext: func(ctx context.Context, _, _ string) (net.Conn, error) {
			return (&net.Dialer{}).DialContext(ctx, "unix", config.DockerSocket)
		}},
	}
	if err := o.removeOrphans(ctx); err != nil {
		return err
	}

	// Do not unlink an active control socket.
	if probe, err := net.DialTimeout("unix", config.Socket, time.Second); err == nil {
		probe.Close()
		return errors.New("PAM control socket is in use")
	}
	if info, err := os.Lstat(config.Socket); err == nil {
		if info.Mode()&os.ModeSocket == 0 {
			return errors.New("invalid PAM control socket path")
		}
		if err := os.Remove(config.Socket); err != nil {
			return err
		}
	}
	listener, err := net.Listen("unix", config.Socket)
	if err != nil {
		return err
	}
	defer listener.Close()
	if err := os.Chmod(config.Socket, 0660); err != nil {
		return err
	}
	mux := http.NewServeMux()
	mux.HandleFunc("POST /sessions", o.start)
	mux.HandleFunc("GET /sessions/{id}/bridge", o.bridge)
	mux.HandleFunc("DELETE /sessions/{id}", o.end)
	server := &http.Server{Handler: mux, ReadHeaderTimeout: 5 * time.Second, ReadTimeout: 10 * time.Second, MaxHeaderBytes: 8192}
	stopped := make(chan struct{})
	go func() {
		select {
		case <-ctx.Done():
			shutdown, cancel := context.WithTimeout(context.Background(), 20*time.Second)
			defer cancel()
			_ = server.Shutdown(shutdown)
		case <-stopped:
		}
	}()
	err = server.Serve(listener)
	close(stopped)
	if !errors.Is(err, http.ErrServerClosed) {
		return err
	}
	o.done.Wait()
	return nil
}

func loadBrowserSeccomp(path string) (string, error) {
	if path == "" {
		return "", nil
	}
	if !filepath.IsAbs(path) {
		return "", errors.New("invalid browser seccomp path")
	}
	file, err := os.Open(path)
	if err != nil {
		return "", err
	}
	defer file.Close()
	const maxSize = 128 * 1024
	profile, err := io.ReadAll(io.LimitReader(file, maxSize+1))
	var rule struct {
		DefaultAction string `json:"defaultAction"`
	}
	if err != nil || len(profile) > maxSize || json.Unmarshal(profile, &rule) != nil ||
		!strings.HasPrefix(rule.DefaultAction, "SCMP_ACT_") ||
		!contains([]string{"SCMP_ACT_ERRNO", "SCMP_ACT_KILL", "SCMP_ACT_KILL_PROCESS", "SCMP_ACT_KILL_THREAD"}, rule.DefaultAction) {
		return "", errors.New("browser seccomp profile must deny by default")
	}
	return "seccomp=" + string(profile), nil
}

func validProtocol(protocol string) bool {
	return protocol == "ssh" || protocol == "rdp" || protocol == "browser"
}

func validTarget(address netip.Addr, port uint16) bool {
	return port != 0 && address.IsGlobalUnicast() && address.Zone() == ""
}

func (o *orchestrator) removeOrphans(ctx context.Context) error {
	filters, _ := json.Marshal(map[string][]string{"label": {ownerLabel + "=" + o.config.Owner}})
	list := "?filters=" + url.QueryEscape(string(filters))
	for _, resource := range []struct{ list, remove string }{
		{"/containers/json" + list + "&all=true", "/containers/"},
		{"/networks" + list, "/networks/"},
	} {
		var items []struct{ ID string }
		if err := o.docker.call(ctx, http.MethodGet, resource.list, nil, &items); err != nil {
			return err
		}
		for _, item := range items {
			path := resource.remove + url.PathEscape(item.ID)
			if resource.remove == "/containers/" {
				path += "?force=true&v=true"
			}
			if err := o.docker.call(ctx, http.MethodDelete, path, nil, nil); err != nil {
				return err
			}
		}
	}
	dirs, err := os.ReadDir(o.config.WorkspaceDir)
	if err != nil {
		return err
	}
	for _, entry := range dirs {
		if uuidPattern.MatchString(entry.Name()) {
			if err := os.RemoveAll(filepath.Join(o.config.WorkspaceDir, entry.Name())); err != nil {
				return err
			}
		}
	}
	return nil
}

func (o *orchestrator) start(w http.ResponseWriter, r *http.Request) {
	var input startRequest
	decoder := json.NewDecoder(http.MaxBytesReader(w, r.Body, 8192))
	decoder.DisallowUnknownFields()
	if decoder.Decode(&input) != nil || decoder.Decode(&struct{}{}) != io.EOF || !uuidPattern.MatchString(input.ID) {
		http.Error(w, "invalid session", http.StatusBadRequest)
		return
	}
	defer clear(input.Credential)
	key := targetKey{input.Company, input.Protocol, netip.AddrPortFrom(input.IP.Unmap(), input.Port)}
	target, approved := o.targets[key]
	if !approved {
		http.Error(w, "target unavailable", http.StatusForbidden)
		return
	}
	ctx, cancel := context.WithTimeout(o.root, time.Hour)
	s := &session{ctx: ctx, cancel: cancel, protocol: input.Protocol}
	o.mu.Lock()
	if _, exists := o.sessions[input.ID]; exists || len(o.sessions) >= maxSessions || o.root.Err() != nil {
		o.mu.Unlock()
		cancel()
		http.Error(w, "session unavailable", http.StatusConflict)
		return
	}
	o.sessions[input.ID] = s
	o.done.Add(1)
	o.mu.Unlock()

	provision, stop := context.WithTimeout(ctx, 25*time.Second)
	detach := context.AfterFunc(r.Context(), stop)
	id, adapter, err := o.provision(provision, ctx, input, target)
	detach()
	stop()
	if err != nil {
		cancel()
		go o.finish(input.ID, nil)
		http.Error(w, "workspace unavailable", http.StatusServiceUnavailable)
		return
	}
	o.mu.Lock()
	s.adapter = adapter
	o.mu.Unlock()
	go o.watch(input.ID, s)
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]string{"container_id": id})
}

func (o *orchestrator) provision(ctx, lifetime context.Context, input startRequest, target Target) (string, net.Conn, error) {
	dir := filepath.Join(o.config.WorkspaceDir, input.ID)
	if err := os.Mkdir(dir, 0711); err != nil {
		return "", nil, err
	}
	control, err := workspaceListener(filepath.Join(dir, "control.sock"))
	if err != nil {
		return "", nil, err
	}
	defer control.Close()
	relay, err := workspaceListener(filepath.Join(dir, "target.sock"))
	if err != nil {
		return "", nil, err
	}
	go relayTarget(lifetime, relay, netip.AddrPortFrom(target.IP.Unmap(), target.Port))

	name := "pam-" + input.ID
	label := map[string]string{ownerLabel: o.config.Owner}
	network := map[string]any{
		"Name": name, "Driver": "bridge", "Internal": true, "EnableIPv6": false, "Labels": label,
		"Options": map[string]string{"com.docker.network.bridge.gateway_mode_ipv4": "isolated"},
	}
	if err := o.docker.call(ctx, http.MethodPost, "/networks/create", network, nil); err != nil {
		return "", nil, err
	}
	security := []string{"no-new-privileges=true"}
	if input.Protocol == "browser" && o.browserSeccomp != "" {
		security = append(security, o.browserSeccomp)
	}
	create := map[string]any{
		"Image": o.config.Images[input.Protocol], "User": "10001:10001", "Labels": label,
		"HostConfig": map[string]any{
			"NetworkMode": name, "ReadonlyRootfs": true, "CapDrop": []string{"ALL"},
			"SecurityOpt": security, "PidsLimit": 256,
			"Memory": 1073741824, "NanoCpus": 1000000000,
			"Tmpfs":     map[string]string{"/tmp": "rw,nosuid,nodev,size=256m"},
			"DNS":       []string{"127.0.0.1"},
			"LogConfig": map[string]string{"Type": "none"},
			"Mounts":    []map[string]any{{"Type": "bind", "Source": dir, "Target": workspacePath, "ReadOnly": true}},
		},
	}
	var result struct{ ID string }
	if err := o.docker.call(ctx, http.MethodPost, "/containers/create?name="+name, create, &result); err != nil {
		return "", nil, err
	}
	if result.ID == "" {
		return "", nil, errors.New("missing Docker container ID")
	}
	if err := o.docker.call(ctx, http.MethodPost, "/containers/"+url.PathEscape(result.ID)+"/start", nil, nil); err != nil {
		return "", nil, err
	}
	deadline, _ := ctx.Deadline()
	_ = control.SetDeadline(deadline)
	stop := context.AfterFunc(ctx, func() { _ = control.Close() })
	defer stop()
	adapter, err := control.Accept()
	if err != nil {
		return "", nil, err
	}
	_ = adapter.SetDeadline(deadline)
	bootstrap, err := json.Marshal(struct {
		Protocol       string          `json:"protocol"`
		SSHHostKey     string          `json:"ssh_host_key,omitempty"`
		RDPCertificate string          `json:"rdp_certificate,omitempty"`
		BrowserOrigin  string          `json:"browser_origin,omitempty"`
		Credential     json.RawMessage `json:"credential"`
	}{input.Protocol, target.SSHHostKey, target.RDPCertificate, target.BrowserOrigin, input.Credential})
	if err == nil {
		err = writeFrame(adapter, 0, bootstrap)
	}
	clear(bootstrap)
	if err != nil {
		adapter.Close()
		return "", nil, err
	}
	kind, ready, err := readFrame(adapter)
	if err != nil || kind != 0 || string(ready) != "ready" {
		adapter.Close()
		return "", nil, errors.New("workspace did not become ready")
	}
	_ = adapter.SetDeadline(time.Time{})
	return result.ID, adapter, nil
}

func workspaceListener(path string) (*net.UnixListener, error) {
	l, err := net.ListenUnix("unix", &net.UnixAddr{Name: path, Net: "unix"})
	if err != nil {
		return nil, err
	}
	if err := os.Chmod(path, 0666); err != nil {
		l.Close()
		return nil, err
	}
	return l, nil
}

func relayTarget(ctx context.Context, listener net.Listener, target netip.AddrPort) {
	defer listener.Close()
	stop := context.AfterFunc(ctx, func() { _ = listener.Close() })
	defer stop()
	slots := make(chan struct{}, 16)
	for {
		in, err := listener.Accept()
		if err != nil {
			return
		}
		select {
		case slots <- struct{}{}:
			go func() {
				defer func() { <-slots }()
				defer in.Close()
				out, err := (&net.Dialer{Timeout: 5 * time.Second}).DialContext(ctx, "tcp", target.String())
				if err != nil {
					return
				}
				defer out.Close()
				stop := context.AfterFunc(ctx, func() { in.Close(); out.Close() })
				defer stop()
				done := make(chan struct{})
				go func() { _, _ = io.Copy(out, in); close(done); out.Close() }()
				_, _ = io.Copy(in, out)
				in.Close()
				<-done
			}()
		default:
			in.Close()
		}
	}
}

func (o *orchestrator) watch(id string, s *session) {
	timer := time.NewTimer(65 * time.Second)
	defer timer.Stop()
	select {
	case <-timer.C:
		o.mu.Lock()
		if !s.attached {
			s.cancel()
		}
		o.mu.Unlock()
		<-s.ctx.Done()
	case <-s.ctx.Done():
	}
	o.finish(id, s.adapter)
}

func (o *orchestrator) finish(id string, adapter net.Conn) {
	defer o.done.Done()
	if adapter != nil {
		adapter.Close()
	}
	name := "pam-" + id
	for {
		ctx, cancel := context.WithTimeout(context.Background(), 15*time.Second)
		containerErr := o.docker.call(ctx, http.MethodDelete, "/containers/"+name+"?force=true&v=true", nil, nil)
		networkErr := o.docker.call(ctx, http.MethodDelete, "/networks/"+name, nil, nil)
		cancel()
		if containerErr == nil && networkErr == nil {
			_ = os.RemoveAll(filepath.Join(o.config.WorkspaceDir, id))
			break
		}
		if o.root.Err() != nil {
			break
		}
		time.Sleep(3 * time.Second)
	}
	o.mu.Lock()
	delete(o.sessions, id)
	o.mu.Unlock()
}

func (o *orchestrator) end(w http.ResponseWriter, r *http.Request) {
	o.mu.Lock()
	s := o.sessions[r.PathValue("id")]
	if s != nil {
		s.cancel()
	}
	o.mu.Unlock()
	w.WriteHeader(http.StatusNoContent)
}

func (o *orchestrator) bridge(w http.ResponseWriter, r *http.Request) {
	if r.Header.Get("Upgrade") != "omnisight-pam" {
		http.Error(w, "upgrade required", http.StatusBadRequest)
		return
	}
	o.mu.Lock()
	s := o.sessions[r.PathValue("id")]
	if s == nil || s.adapter == nil || s.attached || s.ctx.Err() != nil {
		o.mu.Unlock()
		http.Error(w, "session unavailable", http.StatusNotFound)
		return
	}
	s.attached = true
	o.mu.Unlock()
	defer s.cancel()

	conn, buffered, err := http.NewResponseController(w).Hijack()
	if err != nil {
		return
	}
	defer conn.Close()
	_ = conn.SetDeadline(time.Time{})
	if _, err := buffered.WriteString("HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: omnisight-pam\r\n\r\n"); err != nil {
		return
	}
	if buffered.Flush() != nil {
		return
	}
	proxyFrames(s.ctx, conn, buffered.Reader, s.adapter, s.protocol, time.Duration(o.config.IdleSeconds)*time.Second)
}

func proxyFrames(ctx context.Context, downstream net.Conn, reader *bufio.Reader, adapter net.Conn, protocol string, idle time.Duration) {
	done := make(chan struct{})
	stop := context.AfterFunc(ctx, func() { downstream.Close(); adapter.Close() })
	defer stop()
	go func() {
		defer close(done)
		defer adapter.Close()
		deadline := time.Now().Add(idle)
		for {
			if !time.Now().Before(deadline) {
				return
			}
			_ = downstream.SetReadDeadline(deadline)
			kind, data, err := readFrame(reader)
			if err != nil || (kind != 1 && kind != 2) {
				return
			}
			if userActivity(protocol, kind, data) {
				deadline = time.Now().Add(idle)
				if protocol == "browser" {
					continue
				}
			}
			_ = adapter.SetWriteDeadline(time.Now().Add(10 * time.Second))
			if writeFrame(adapter, kind, data) != nil {
				return
			}
		}
	}()
	for {
		kind, data, err := readFrame(adapter)
		if err != nil || (kind != 1 && kind != 2) {
			break
		}
		_ = downstream.SetWriteDeadline(time.Now().Add(10 * time.Second))
		if writeFrame(downstream, kind, data) != nil {
			break
		}
	}
	downstream.Close()
	<-done
}

func userActivity(protocol string, kind byte, data []byte) bool {
	switch protocol {
	case "ssh":
		return len(data) != 0
	case "browser":
		// VNC framebuffer acknowledgements must not keep an idle session alive.
		return kind == 1 && bytes.Equal(data, []byte("activity"))
	case "rdp":
		if kind != 1 {
			return false
		}
		reader := bufio.NewReader(bytes.NewReader(data))
		for {
			fields, err := readGuac(reader)
			if err != nil {
				return false
			}
			switch fields[0] {
			case "key", "mouse", "touch", "size":
				return true
			}
		}
	default:
		return false
	}
}

func readFrame(r io.Reader) (byte, []byte, error) {
	var header [5]byte
	if _, err := io.ReadFull(r, header[:]); err != nil {
		return 0, nil, err
	}
	size := binary.BigEndian.Uint32(header[1:])
	if size > maxFrame {
		return 0, nil, errors.New("PAM frame too large")
	}
	data := make([]byte, size)
	_, err := io.ReadFull(r, data)
	return header[0], data, err
}

func writeFrame(w io.Writer, kind byte, data []byte) error {
	if len(data) > maxFrame {
		return errors.New("PAM frame too large")
	}
	var header [5]byte
	header[0] = kind
	binary.BigEndian.PutUint32(header[1:], uint32(len(data)))
	if _, err := w.Write(header[:]); err != nil {
		return err
	}
	_, err := w.Write(data)
	return err
}
