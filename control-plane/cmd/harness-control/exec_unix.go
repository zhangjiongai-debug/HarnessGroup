//go:build unix

package main

import (
	"os"
	"syscall"
)

func execSelf(exePath string) error {
	return syscall.Exec(exePath, os.Args, os.Environ())
}
