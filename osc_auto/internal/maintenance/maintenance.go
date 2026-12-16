package maintenance

import (
	"context"
	"fmt"
	"log/slog"
	"os"
	"strings"
	"time"

	"github.com/jackc/pgx/v5"
)

type Scheduler struct {
	config *pgx.ConnConfig
}

func New(passwordFile, host string) (*Scheduler, error) {
	if host == "" {
		return nil, fmt.Errorf("MAINTENANCE_DB_HOST is required")
	}
	password, err := os.ReadFile(passwordFile)
	if err != nil {
		return nil, fmt.Errorf("cannot read maintenance credential")
	}
	config, err := pgx.ParseConfig("")
	if err != nil {
		return nil, fmt.Errorf("invalid PostgreSQL configuration")
	}
	config.Host = host
	config.TLSConfig = nil
	config.Fallbacks = nil
	config.Port = 5432
	config.Database = "omnisight"
	config.User = "omnisight_maintenance"
	config.Password = strings.TrimRight(string(password), "\r\n")
	if config.Password == "" {
		return nil, fmt.Errorf("empty maintenance credential")
	}
	config.ConnectTimeout = 5 * time.Second
	return &Scheduler{config: config}, nil
}

func (s *Scheduler) Run(ctx context.Context) {
	ticker := time.NewTicker(time.Minute)
	defer ticker.Stop()
	for {
		s.runOnce(ctx)
		select {
		case <-ctx.Done():
			return
		case <-ticker.C:
		}
	}
}

func (s *Scheduler) runOnce(ctx context.Context) {
	call, cancel := context.WithTimeout(ctx, 45*time.Second)
	defer cancel()
	conn, err := pgx.ConnectConfig(call, s.config.Copy())
	if err == nil {
		defer conn.Close(context.Background())
		_, err = conn.Exec(call, "CALL public.run_database_maintenance()")
	}
	if err != nil && ctx.Err() == nil {
		slog.Error("database maintenance failed")
	}
}
