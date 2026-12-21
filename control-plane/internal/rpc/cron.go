package rpc

import (
	"errors"
	"fmt"
	"strconv"
	"strings"
	"time"
)

// Numeric, five-field cron. Sunday accepts both 0 and 7. Restricted
// day-of-month and weekday fields use the traditional OR semantics.
func cronMatches(expr string, t time.Time) (bool, error) {
	fields := strings.Fields(expr)
	if len(fields) != 5 {
		return false, errors.New("需要五段 Cron（分 时 日 月 星期）")
	}
	values := []int{t.Minute(), t.Hour(), t.Day(), int(t.Month()), int(t.Weekday())}
	var hit [5]bool
	for i, field := range fields {
		lo, hi := []int{0, 0, 1, 1, 0}[i], []int{59, 23, 31, 12, 7}[i]
		for _, item := range strings.Split(field, ",") {
			invalid := fmt.Errorf("Cron 第 %d 段无效 %q，范围 %d–%d", i+1, item, lo, hi)
			base, stepText, stepped := strings.Cut(item, "/")
			step := 1
			if stepped {
				n, err := strconv.ParseUint(stepText, 10, 31)
				if err != nil || n == 0 {
					return false, invalid
				}
				step = int(n)
			}
			start, end := lo, hi
			if base != "*" {
				left, right, ranged := strings.Cut(base, "-")
				if !ranged {
					if stepped {
						return false, invalid
					}
					right = left
				}
				a, e1 := strconv.ParseUint(left, 10, 8)
				b, e2 := strconv.ParseUint(right, 10, 8)
				start, end = int(a), int(b)
				if e1 != nil || e2 != nil || start < lo || end > hi || start > end {
					return false, invalid
				}
			}
			match := func(v int) bool { return v >= start && v <= end && (v-start)%step == 0 }
			hit[i] = hit[i] || match(values[i]) || (i == 4 && values[i] == 0 && match(7))
		}
	}
	day := hit[2] && hit[4]
	if fields[2] != "*" && fields[4] != "*" {
		day = hit[2] || hit[4]
	}
	return hit[0] && hit[1] && day && hit[3], nil
}
