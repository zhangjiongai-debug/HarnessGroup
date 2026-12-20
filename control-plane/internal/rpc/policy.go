package rpc

import (
	"fmt"
	"strings"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"google.golang.org/protobuf/proto"
	"google.golang.org/protobuf/reflect/protoreflect"
)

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
