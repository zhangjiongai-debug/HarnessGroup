package rpc

import (
	"fmt"
	"regexp"
	"strings"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"google.golang.org/protobuf/proto"
	"google.golang.org/protobuf/reflect/protoreflect"
)

func normalizeCommandPrefix(raw string) string {
	return strings.Join(strings.Fields(strings.TrimSpace(raw)), " ")
}

func normalizeAndValidatePolicy(p *v1.ExecutionPolicy) error {
	if p == nil {
		return nil
	}
	if len(p.AllowedCommandPrefixes) > 0 {
		cleaned := make([]string, 0, len(p.AllowedCommandPrefixes))
		seen := make(map[string]struct{}, len(p.AllowedCommandPrefixes))
		for _, raw := range p.AllowedCommandPrefixes {
			norm := normalizeCommandPrefix(raw)
			if norm == "" {
				return fmt.Errorf("允许的命令前缀不能为空")
			}
			if strings.ContainsAny(norm, ";|&`><\r\n") || strings.Contains(norm, "$(") {
				return fmt.Errorf("允许的命令前缀 %q 不能包含管道、重定向或命令替换符号", norm)
			}
			if _, ok := seen[norm]; !ok {
				seen[norm] = struct{}{}
				cleaned = append(cleaned, norm)
			}
		}
		p.AllowedCommandPrefixes = cleaned
	}
	if len(p.DeniedCommandPrefixes) > 0 {
		cleaned := make([]string, 0, len(p.DeniedCommandPrefixes))
		seen := make(map[string]struct{}, len(p.DeniedCommandPrefixes))
		for _, raw := range p.DeniedCommandPrefixes {
			norm := normalizeCommandPrefix(raw)
			if norm == "" {
				return fmt.Errorf("禁止的命令前缀不能为空")
			}
			if _, ok := seen[norm]; !ok {
				seen[norm] = struct{}{}
				cleaned = append(cleaned, norm)
			}
		}
		p.DeniedCommandPrefixes = cleaned
	}
	if p.Sandbox != nil {
		if len(p.Sandbox.ExtraWritablePaths) > 0 {
			cleaned := make([]string, 0, len(p.Sandbox.ExtraWritablePaths))
			seen := make(map[string]struct{}, len(p.Sandbox.ExtraWritablePaths))
			for _, raw := range p.Sandbox.ExtraWritablePaths {
				trimmed := strings.TrimSpace(raw)
				if trimmed == "" {
					return fmt.Errorf("额外可写目录不能为空")
				}
				if trimmed == "/" {
					return fmt.Errorf("额外可写目录不能设置为根目录 '/'")
				}
				if _, ok := seen[trimmed]; !ok {
					seen[trimmed] = struct{}{}
					cleaned = append(cleaned, trimmed)
				}
			}
			p.Sandbox.ExtraWritablePaths = cleaned
		}
		if len(p.Sandbox.ProtectedWritePaths) > 0 {
			cleaned := make([]string, 0, len(p.Sandbox.ProtectedWritePaths))
			seen := make(map[string]struct{}, len(p.Sandbox.ProtectedWritePaths))
			for _, raw := range p.Sandbox.ProtectedWritePaths {
				trimmed := strings.TrimSpace(raw)
				if trimmed == "" {
					return fmt.Errorf("受保护路径不能为空")
				}
				if _, ok := seen[trimmed]; !ok {
					seen[trimmed] = struct{}{}
					cleaned = append(cleaned, trimmed)
				}
			}
			p.Sandbox.ProtectedWritePaths = cleaned
		}
	}
	if len(p.Hooks) > 0 {
		cleaned := make([]*v1.ShellHookSpec, 0, len(p.Hooks))
		for i, h := range p.Hooks {
			if h == nil {
				continue
			}
			switch h.Stage {
			case v1.HookStage_HOOK_STAGE_USER_PROMPT_SUBMIT,
				v1.HookStage_HOOK_STAGE_PRE_TOOL_USE,
				v1.HookStage_HOOK_STAGE_POST_TOOL_USE,
				v1.HookStage_HOOK_STAGE_STOP:
			default:
				return fmt.Errorf("第 %d 条 Shell 钩子缺少有效阶段（UserPromptSubmit/PreToolUse/PostToolUse/Stop）", i+1)
			}
			h.Command = strings.TrimSpace(h.Command)
			if h.Command == "" {
				return fmt.Errorf("第 %d 条 Shell 钩子的命令不能为空", i+1)
			}
			h.Matcher = strings.TrimSpace(h.Matcher)
			if h.Matcher != "" && h.Matcher != "*" {
				if _, err := regexp.Compile("^(?:" + h.Matcher + ")$"); err != nil {
					return fmt.Errorf("第 %d 条 Shell 钩子的工具匹配正则 %q 无效: %v", i+1, h.Matcher, err)
				}
			}
			if h.TimeoutSec <= 0 {
				h.TimeoutSec = 30
			} else if h.TimeoutSec > 600 {
				h.TimeoutSec = 600
			}
			h.Name = strings.TrimSpace(h.Name)
			cleaned = append(cleaned, h)
		}
		p.Hooks = cleaned
	}
	if p.Memory != nil {
		if p.Memory.ConsolidateThreshold < 0 {
			p.Memory.ConsolidateThreshold = 0
		}
		if p.Memory.ConsolidateMinNewWrites < 0 {
			p.Memory.ConsolidateMinNewWrites = 0
		}
		if p.Memory.ConsolidateCooldownSec < 0 {
			p.Memory.ConsolidateCooldownSec = 0
		}
	}
	return nil
}

// Plain proto3 scalars at their zero value and empty lists have no presence on
// the wire. Validate their explicit paths before admission, including queued turns.
func validatePolicyFields(paths []string) error {
	desc := (&v1.ExecutionPolicy{}).ProtoReflect().Descriptor()
	for _, path := range paths {
		fields := desc.Fields()
		name := path
		if tail, ok := strings.CutPrefix(path, "sandbox."); ok {
			fields = desc.Fields().ByName("sandbox").Message().Fields()
			name = tail
		} else if tail, ok := strings.CutPrefix(path, "tool_features."); ok {
			fields = desc.Fields().ByName("tool_features").Message().Fields()
			name = tail
		} else if tail, ok := strings.CutPrefix(path, "memory."); ok {
			fields = desc.Fields().ByName("memory").Message().Fields()
			name = tail
		}
		fd := fields.ByName(protoreflect.Name(name))
		if fd == nil || (fd.Message() != nil && !fd.IsList()) {
			return fmt.Errorf("invalid policy_override_fields path %q", path)
		}
	}
	return nil
}

func resolvePolicy(override *v1.ExecutionPolicy, proj *store.StoredProject, paths ...string) *v1.ExecutionPolicy {
	base := defaultPolicy()
	if proj != nil && proj.Project.GetDefaultPolicy() != nil {
		base = proto.Clone(proj.Project.DefaultPolicy).(*v1.ExecutionPolicy)
	}
	if override == nil && len(paths) == 0 {
		return base
	}
	patch := &v1.ExecutionPolicy{}
	if override != nil {
		patch = proto.Clone(override).(*v1.ExecutionPolicy)
	}
	explicit := toSet(paths)
	// Preserve the worker's sandbox default when only a nested field changes.
	if base.Sandbox == nil && (patch.Sandbox != nil || hasSandboxField(paths)) {
		base.Sandbox = &v1.SandboxPolicy{Enabled: true, AllowNetwork: true}
	}
	if base.ToolFeatures == nil && (patch.ToolFeatures != nil || hasToolFeaturesField(paths)) {
		base.ToolFeatures = &v1.ToolFeaturePolicy{}
	}
	if base.Memory == nil && (patch.Memory != nil || hasMemoryField(paths)) {
		base.Memory = &v1.MemoryPolicy{}
	}
	applyPolicyFields(base.ProtoReflect(), patch.ProtoReflect(), "", explicit)
	return base
}

func hasMemoryField(paths []string) bool {
	for _, p := range paths {
		if strings.HasPrefix(p, "memory.") {
			return true
		}
	}
	return false
}

func hasSandboxField(paths []string) bool {
	for _, p := range paths {
		if strings.HasPrefix(p, "sandbox.") {
			return true
		}
	}
	return false
}

func hasToolFeaturesField(paths []string) bool {
	for _, p := range paths {
		if strings.HasPrefix(p, "tool_features.") {
			return true
		}
	}
	return false
}

func applyPolicyFields(dst, src protoreflect.Message, prefix string, explicit map[string]struct{}) {
	fields := src.Descriptor().Fields()
	for i := 0; i < fields.Len(); i++ {
		fd := fields.Get(i)
		path := prefix + string(fd.Name())
		if fd.Message() != nil && !fd.IsList() {
			if dst.Has(fd) {
				applyPolicyFields(dst.Mutable(fd).Message(), src.Get(fd).Message(), path+".", explicit)
			}
			continue
		}
		if src.Has(fd) {
			dst.Set(fd, src.Get(fd))
		} else if _, ok := explicit[path]; ok {
			if fd.IsList() {
				dst.Clear(fd)
			} else {
				dst.Set(fd, fd.Default())
			}
		}
	}
}
