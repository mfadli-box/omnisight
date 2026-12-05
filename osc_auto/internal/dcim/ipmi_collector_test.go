package dcim

import (
	"context"
	"encoding/json"
	"io"
	"net/http"
	"strings"
	"testing"
)

func TestParseIPMISensors(t *testing.T) {
	r := parseIPMISensors("CPU1 Temp | 86.000 | degrees C | ok\nCPU2 Temp | 89.000 | degrees C | ok\nFAN1 | 3200.000 | RPM | ok\nSystem Power | 410.000 | Watts | ok\nCPU3 Temp | na | degrees C | ns")
	if r.CPUTemperatureC == nil || *r.CPUTemperatureC != 89 || r.FanRPM == nil || *r.FanRPM != 3200 || r.PowerWatts == nil || *r.PowerWatts != 410 {
		t.Fatalf("unexpected reading: %+v", r)
	}
	if p := parseIPMIPower("Instantaneous power reading: 425 Watts\n"); p == nil || *p != 425 {
		t.Fatalf("unexpected DCMI power: %v", p)
	}
}

func TestOpenBMCCollect(t *testing.T) {
	client := &http.Client{Transport: roundTripFunc(func(r *http.Request) (*http.Response, error) {
		if r.URL.Host != "bmc.example" || r.Header.Get("Authorization") == "" {
			t.Error("unexpected OpenBMC request")
		}
		body := `{"PowerControl":[{"PowerConsumedWatts":420}]}`
		if r.URL.Path == "/redfish/v1/Chassis/chassis/Thermal" {
			body = `{"Temperatures":[{"Name":"CPU 1","ReadingCelsius":87},{"Name":"CPU 2","ReadingCelsius":90}],"Fans":[{"Reading":4200,"ReadingUnits":"RPM"}]}`
		} else if r.URL.Path != "/redfish/v1/Chassis/chassis/Power" {
			t.Errorf("unexpected path: %s", r.URL.Path)
		}
		return &http.Response{StatusCode: http.StatusOK, Body: io.NopCloser(strings.NewReader(body)), Header: http.Header{}, Request: r}, nil
	})}
	r, err := (OpenBMC{BaseURL: "https://bmc.example", ChassisID: "chassis", Username: "user", Password: "password", Client: client}).Collect(context.Background())
	if err != nil || r.CPUTemperatureC == nil || *r.CPUTemperatureC != 90 || r.FanRPM == nil || *r.FanRPM != 4200 || r.PowerWatts == nil || *r.PowerWatts != 420 {
		t.Fatalf("unexpected OpenBMC reading: %+v, %v", r, err)
	}
}

type fixedSource struct{ temperature float64 }

func (s *fixedSource) Collect(context.Context) (Reading, error) {
	return Reading{CPUTemperatureC: &s.temperature}, nil
}

func TestOverheatAlertImmediateAndRearmed(t *testing.T) {
	var order []string
	var alertPayload struct {
		Type         string  `json:"type"`
		TemperatureC float64 `json:"temperature_c"`
	}
	handler := http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Header.Get("X-Agent-ID") != "agent-1" || r.Header.Get("X-Agent-Signature") == "" {
			t.Error("missing agent authentication")
		}
		if r.URL.Path == "/alert" {
			order = append(order, "alert")
			if err := json.NewDecoder(r.Body).Decode(&alertPayload); err != nil {
				t.Error(err)
			}
		} else {
			order = append(order, "telemetry")
		}
	})
	client := &http.Client{Transport: roundTripFunc(func(r *http.Request) (*http.Response, error) {
		w := &recordingWriter{header: http.Header{}}
		handler.ServeHTTP(w, r)
		return &http.Response{StatusCode: http.StatusOK, Header: w.header, Body: io.NopCloser(strings.NewReader("")), Request: r}, nil
	})}
	source := &fixedSource{temperature: 86}
	w := &Worker{Source: source, AgentID: "agent-1", Secret: []byte("test-key"), AlertURL: "http://127.0.0.1/alert", TelemetryURL: "http://127.0.0.1/telemetry", Client: client}
	for _, temp := range []float64{86, 87, 85, 86} {
		source.temperature = temp
		if err := w.Cycle(context.Background()); err != nil {
			t.Fatal(err)
		}
	}
	want := []string{"alert", "telemetry", "telemetry", "telemetry", "alert", "telemetry"}
	if len(order) != len(want) {
		t.Fatalf("request order: %v", order)
	}
	for i := range want {
		if order[i] != want[i] {
			t.Fatalf("request order: %v", order)
		}
	}
	if alertPayload.Type != "CPU_OVERHEAT" || alertPayload.TemperatureC != 86 {
		t.Fatalf("unexpected alert: %+v", alertPayload)
	}
}

func TestOverheatAlertRetriesAfterFailure(t *testing.T) {
	attempts := 0
	client := &http.Client{Transport: roundTripFunc(func(r *http.Request) (*http.Response, error) {
		status := http.StatusOK
		if r.URL.Path == "/alert" {
			attempts++
			if attempts == 1 {
				status = http.StatusServiceUnavailable
			}
		}
		return &http.Response{StatusCode: status, Body: io.NopCloser(strings.NewReader("")), Header: http.Header{}, Request: r}, nil
	})}
	source := &fixedSource{temperature: 86}
	w := &Worker{Source: source, AgentID: "agent-1", Secret: []byte("test-key"), AlertURL: "http://127.0.0.1/alert", TelemetryURL: "http://127.0.0.1/telemetry", Client: client}
	if err := w.Cycle(context.Background()); err == nil {
		t.Fatal("expected alert delivery failure")
	}
	if err := w.Cycle(context.Background()); err != nil || attempts != 2 {
		t.Fatalf("alert was not retried: attempts=%d err=%v", attempts, err)
	}
}

type roundTripFunc func(*http.Request) (*http.Response, error)

func (f roundTripFunc) RoundTrip(r *http.Request) (*http.Response, error) { return f(r) }

type recordingWriter struct{ header http.Header }

func (w *recordingWriter) Header() http.Header         { return w.header }
func (w *recordingWriter) Write(p []byte) (int, error) { return len(p), nil }
func (w *recordingWriter) WriteHeader(int)             {}
