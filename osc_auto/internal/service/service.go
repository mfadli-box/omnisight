package service

import "context"

// Work starts the agent and calls ready when initialization succeeds.
type Work func(context.Context, func()) error

type ServiceAdapter interface {
	Run(Work) error
	Control(action string) error
}

const Name = "OmniSightAgent"
