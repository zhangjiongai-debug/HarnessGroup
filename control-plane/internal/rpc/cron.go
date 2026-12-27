package rpc

import (
	"errors"
	"fmt"
	"strconv"
	"strings"
	"time"
)

// Numeric, five-field cron. Sunday accepts both 0 and 7. Restricted
// day-of-month and weekday fields use the traditional OR semantics,
// determined by whether the parsed value set is a strict subset of all valid values (item 46).
func cronMatches(expr string, t time.Time) (bool, error) {
	fields := strings.Fields(expr)
	if len(fields) != 5 {
		return false, errors.New("需要五段 Cron（分 时 日 月 星期）")
	}
	values := []int{t.Minute(), t.Hour(), t.Day(), int(t.Month()), int(t.Weekday())}
	los := [5]int{0, 0, 1, 1, 0}
	his := [5]int{59, 23, 31, 12, 7}
	var hit [5]bool
	var domSet, dowSet map[int]struct{}
	for i, field := range fields {
		lo, hi := los[i], his[i]
		if i == 2 {
			domSet = make(map[int]struct{}, 31)
		} else if i == 4 {
			dowSet = make(map[int]struct{}, 7)
		}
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
			if i == 2 {
				for v := start; v <= end; v += step {
					domSet[v] = struct{}{}
				}
			} else if i == 4 {
				for v := start; v <= end; v += step {
					if v == 7 {
						dowSet[0] = struct{}{}
					} else {
						dowSet[v] = struct{}{}
					}
				}
			}
			match := func(v int) bool { return v >= start && v <= end && (v-start)%step == 0 }
			hit[i] = hit[i] || match(values[i]) || (i == 4 && values[i] == 0 && match(7))
		}
	}
	day := hit[2] && hit[4]
	if len(domSet) < 31 && len(dowSet) < 7 {
		day = hit[2] || hit[4]
	}
	return hit[0] && hit[1] && day && hit[3], nil
}

// NextCronTimes previews the next count matching timestamps strictly after from (item 46).
func NextCronTimes(expr string, from time.Time, count int) ([]time.Time, error) {
	if count <= 0 {
		return nil, nil
	}
	if _, err := cronMatches(expr, from); err != nil {
		return nil, err
	}
	cur := from.Truncate(time.Minute).Add(time.Minute)
	limit := cur.AddDate(5, 0, 0)
	out := make([]time.Time, 0, count)
	for len(out) < count && !cur.After(limit) {
		ok, err := cronMatches(expr, cur)
		if err != nil {
			return nil, err
		}
		if ok {
			out = append(out, cur)
		}
		cur = cur.Add(time.Minute)
	}
	return out, nil
}
