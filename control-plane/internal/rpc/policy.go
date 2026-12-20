package rpc

import (
	"fmt"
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
		base.Sandbox = &v1.SandboxPolicy{Enabled: true}
	}
	if base.ToolFeatures == nil && (patch.ToolFeatures != nil || hasToolFeaturesField(paths)) {
		base.ToolFeatures = &v1.ToolFeaturePolicy{}
	}
	applyPolicyFields(base.ProtoReflect(), patch.ProtoReflect(), "", explicit)
	return base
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
