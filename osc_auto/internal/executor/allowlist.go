package executor

import (
	"regexp"
	"runtime"
)

type commandSpec struct {
	executable       string
	prefix           []string
	suffix           []string
	argumentPatterns []*regexp.Regexp
	minimumArguments int
}

// commandsForHost is defined by the application and has no runtime registration API.
func commandsForHost() map[string]commandSpec {
	switch runtime.GOOS {
	case "linux":
		return map[string]commandSpec{
			"system_status": {executable: "/usr/bin/uptime"},
			"disk_cleanup_check": {
				executable:       "/bin/df",
				prefix:           []string{"-P"},
				suffix:           []string{"/"},
				argumentPatterns: []*regexp.Regexp{regexp.MustCompile(`^-h$`)},
			},
		}
	case "windows":
		return map[string]commandSpec{
			"system_status": {executable: `C:\Windows\System32\systeminfo.exe`},
		}
	default:
		return map[string]commandSpec{}
	}
}
