package rpc

import (
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"regexp"
	"strings"
	"unicode/utf8"
)

const workflowLimit = 200
const workflowChars = 100000

var workflowName = regexp.MustCompile(`^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$`)
var workflowRef = regexp.MustCompile(`^[\pL\pN_:-]+(\.[\pL\pN_:-]+)*$`)
var workflowIndex = regexp.MustCompile(`\[[0-9]+\]$`)

type workflowDefinition struct {
	Name        string          `json:"name"`
	Description string          `json:"description"`
	Phases      []workflowPhase `json:"phases"`
	Output      *string         `json:"output,omitempty"`
}
type workflowPhase struct {
	Name     string `json:"name"`
	Parallel *bool  `json:"parallel,omitempty"`
	ForEach  string `json:"forEach,omitempty"`
	Steps    []struct {
		Label     string `json:"label"`
		Prompt    string `json:"prompt"`
		MaxTokens *int   `json:"maxTokens,omitempty"`
	} `json:"steps"`
}

// Walk once. Braces in user input or generated text are always literal.
func workflowRender(src string, lookup func(string) (string, error)) (string, error) {
	var b strings.Builder
	for {
		prefix, rest, found := strings.Cut(src, "{{")
		b.WriteString(prefix)
		if !found {
			break
		}
		key, tail, ok := strings.Cut(rest, "}}")
		if !ok {
			return "", errors.New("占位符缺少结束标记")
		}
		value, err := lookup(strings.TrimSpace(key))
		if err != nil {
			return "", err
		}
		b.WriteString(value)
		if b.Len() > 4*workflowChars {
			return "", errors.New("渲染长度超过 100000 字符")
		}
		src = tail
	}
	if utf8.RuneCountInString(b.String()) > workflowChars {
		return "", errors.New("渲染长度超过 100000 字符")
	}
	return b.String(), nil
}

func parseWorkflow(raw string) (workflowDefinition, map[string]string, error) {
	var d workflowDefinition
	if len(raw) > 512<<10 {
		return d, nil, errors.New("定义超过 512 KiB")
	}
	dec := json.NewDecoder(strings.NewReader(raw))
	dec.DisallowUnknownFields()
	if err := dec.Decode(&d); err != nil {
		return d, nil, err
	}
	if dec.Decode(new(any)) != io.EOF || !workflowName.MatchString(d.Name) || len(d.Phases) == 0 || len(d.Description) > 4096 {
		return d, nil, errors.New("请检查 JSON、名称（字母或数字开头，允许 ._-，最长 64）、描述和阶段")
	}
	required := map[string]string{}
	phases, labels := map[string]bool{}, map[string]bool{}
	item := false
	check := func(key string) (string, error) {
		kind, name, _ := strings.Cut(key, ".")
		switch {
		case key == "args", key == "item" && item, kind == "phases" && phases[name]:
		case kind == "args" && workflowRef.MatchString(name):
			if required[name] == "" {
				required[name] = "required"
			}
		case kind == "steps":
			base := workflowIndex.ReplaceAllString(name, "")
			if loop, ok := labels[base]; !ok || loop != (base != name) {
				return "", fmt.Errorf("无效步骤引用 %s，循环步骤需指定下标", key)
			}
		default:
			return "", fmt.Errorf("无效引用 %q", key)
		}
		return "", nil
	}
	count := 0
	for _, p := range d.Phases {
		if !workflowRef.MatchString(p.Name) || len(p.Name) > 128 || phases[p.Name] || len(p.Steps) == 0 {
			return d, nil, fmt.Errorf("阶段 %q 名称无效、重复或缺少步骤", p.Name)
		}
		item = p.ForEach != ""
		if item {
			if _, err := check(p.ForEach); err != nil {
				return d, nil, err
			}
			if strings.HasPrefix(p.ForEach, "args.") {
				required[p.ForEach[5:]] = "array"
			} else if !strings.HasPrefix(p.ForEach, "steps.") {
				return d, nil, errors.New("forEach 需要 args.* 或 steps.*")
			}
		}
		for _, s := range p.Steps {
			count++
			if count > workflowLimit || !workflowRef.MatchString(s.Label) || len(s.Label) > 128 || strings.TrimSpace(s.Prompt) == "" || utf8.RuneCountInString(s.Prompt) > workflowChars || s.MaxTokens != nil && (*s.MaxTokens < 1 || *s.MaxTokens > 32000) {
				return d, nil, fmt.Errorf("步骤 %q 无效，请检查名称、提示词、步骤数及 maxTokens (1–32000)", s.Label)
			}
			if _, err := workflowRender(s.Prompt, check); err != nil {
				return d, nil, fmt.Errorf("%s: %w", s.Label, err)
			}
		}
		phases[p.Name] = true
		for _, s := range p.Steps {
			if _, ok := labels[s.Label]; ok {
				return d, nil, fmt.Errorf("重复步骤 %s", s.Label)
			}
			labels[s.Label] = item
		}
	}
	item = false
	if d.Output != nil {
		if _, err := workflowRender(*d.Output, check); err != nil {
			return d, nil, err
		}
	}
	return d, required, nil
}

func workflowArg(args map[string]any, path string) any {
	if v, ok := args[path]; ok {
		return v
	}
	var v any = args
	for _, part := range strings.Split(path, ".") {
		m, _ := v.(map[string]any)
		v = m[part]
	}
	return v
}
func workflowString(v any) string {
	if x, ok := v.(string); ok {
		return x
	}
	b, _ := json.Marshal(v)
	return string(b)
}
func workflowArgs(raw json.RawMessage, required map[string]string) (map[string]any, error) {
	args := map[string]any{}
	if len(raw) > 0 && string(raw) != "null" {
		if raw[0] == '"' {
			var s string
			if err := json.Unmarshal(raw, &s); err != nil {
				return nil, err
			}
			raw = []byte(s)
		}
		if !json.Valid(raw) || len(raw) > 512<<10 {
			return nil, errors.New("参数需为 JSON 对象，最多 512 KiB")
		}
		dec := json.NewDecoder(strings.NewReader(string(raw)))
		dec.UseNumber()
		if dec.Decode(&args) != nil || args == nil {
			return nil, errors.New("args 必须是 JSON 对象")
		}
	}
	for key, kind := range required {
		v := workflowArg(args, key)
		if v == nil || strings.TrimSpace(workflowString(v)) == "" {
			return nil, fmt.Errorf("缺少必填参数 %s", key)
		}
		if _, ok := v.([]any); kind == "array" && !ok {
			return nil, fmt.Errorf("%s 必须为数组", key)
		}
	}
	return args, nil
}
