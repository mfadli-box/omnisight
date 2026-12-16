//go:build !linux && !windows

package service

import (
	"context"
	"errors"
	"os"
	"os/signal"
)

type adapter struct{}

func New() ServiceAdapter { return adapter{} }
func (adapter) Run(work Work) error {
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt)
	defer stop()
	return work(ctx, func() {})
}
func (adapter) Control(string) error {
	return errors.New("service control is unavailable on this platform")
}
