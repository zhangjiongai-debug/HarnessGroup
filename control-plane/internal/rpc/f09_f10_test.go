package rpc

import (
	"context"
	"testing"

	"connectrpc.com/connect"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func TestF09F10SkillValidationPreservationScopeAndTurnSelection(t *testing.T) {
	ctx := context.Background()
	_, _, _, cat, execSvc := newTestServices(t)

	// 1. Validation rejects malformed frontmatter, invalid names, and unsafe bundled paths.
	badCases := []*v1.UpsertSkillRequest{
		{
			ProjectId: "p1",
			Skill: &v1.SkillBundle{
				Scope:   "project",
				Name:    "123-bad",
				SkillMd: "---\nname: 123-bad\ndescription: x\n---\nbody\n",
			},
		},
		{
			ProjectId: "p1",
			Skill: &v1.SkillBundle{
				Scope:   "project",
				Name:    "missing-desc",
				SkillMd: "---\nname: missing-desc\n---\nbody\n",
			},
		},
		{
			ProjectId: "",
			Skill: &v1.SkillBundle{
				Scope:   "project",
				Name:    "proj-skill",
				SkillMd: "---\nname: proj-skill\ndescription: ok\n---\nbody\n",
			},
		},
		{
			ProjectId: "p1",
			Skill: &v1.SkillBundle{
				Scope:   "project",
				Name:    "unsafe-path",
				SkillMd: "---\nname: unsafe-path\ndescription: ok\n---\nbody\n",
				BundledFiles: []*v1.SkillFile{
					{RelPath: "../escape.sh", Content: []byte("echo no")},
				},
			},
		},
		{
			ProjectId: "p1",
			Skill: &v1.SkillBundle{
				Scope:   "project",
				Name:    "collide-md",
				SkillMd: "---\nname: collide-md\ndescription: ok\n---\nbody\n",
				BundledFiles: []*v1.SkillFile{
					{RelPath: "SKILL.md", Content: []byte("bad")},
				},
			},
		},
	}
	for i, req := range badCases {
		if _, err := cat.UpsertSkill(ctx, connect.NewRequest(req)); err == nil {
			t.Fatalf("case %d: expected validation error, got nil", i)
		}
	}

	// 2. Create project skill with executable script and data file.
	created, err := cat.UpsertSkill(ctx, connect.NewRequest(&v1.UpsertSkillRequest{
		ProjectId: "p1",
		Skill: &v1.SkillBundle{
			Scope:   "project",
			SkillMd: "---\nname: deploy-check\ndescription: Initial deploy check\n---\n# Deploy\nRun scripts/check.sh\n",
			BundledFiles: []*v1.SkillFile{
				{RelPath: "scripts/check.sh", Content: []byte("#!/bin/sh\necho ok\n"), Executable: true},
				{RelPath: "templates/note.txt", Content: []byte("hello"), Executable: false},
			},
		},
	}))
	if err != nil {
		t.Fatalf("UpsertSkill create: %v", err)
	}
	sk := created.Msg.Skill
	if sk.Id == "" || sk.Name != "deploy-check" || sk.Description != "Initial deploy check" {
		t.Fatalf("unexpected saved skill metadata: %+v", sk)
	}
	if len(sk.BundledFiles) != 2 || !sk.BundledFiles[0].Executable {
		t.Fatalf("expected 2 bundled files with executable bit preserved: %+v", sk.BundledFiles)
	}

	// 3. Edit SKILL.md without sending bundled_files (replace_bundled_files=false):
	// existing scripts and executable bit MUST be preserved!
	edited, err := cat.UpsertSkill(ctx, connect.NewRequest(&v1.UpsertSkillRequest{
		ProjectId:           "p1",
		ReplaceBundledFiles: false,
		Skill: &v1.SkillBundle{
			Id:      sk.Id,
			Scope:   "project",
			Name:    "deploy-check",
			SkillMd: "---\nname: deploy-check\ndescription: Updated deploy check\n---\n# Deploy v2\n",
		},
	}))
	if err != nil {
		t.Fatalf("UpsertSkill edit markdown: %v", err)
	}
	if edited.Msg.Skill.Description != "Updated deploy check" {
		t.Fatalf("expected updated description, got %q", edited.Msg.Skill.Description)
	}
	if len(edited.Msg.Skill.BundledFiles) != 2 || !edited.Msg.Skill.BundledFiles[0].Executable || string(edited.Msg.Skill.BundledFiles[0].Content) != "#!/bin/sh\necho ok\n" {
		t.Fatalf("editing markdown dropped scripts or executable bit: %+v", edited.Msg.Skill.BundledFiles)
	}

	// 4. Explicit replace_bundled_files=true updates/clears bundled files.
	replaced, err := cat.UpsertSkill(ctx, connect.NewRequest(&v1.UpsertSkillRequest{
		ProjectId:           "p1",
		ReplaceBundledFiles: true,
		Skill: &v1.SkillBundle{
			Id:      sk.Id,
			Scope:   "project",
			Name:    "deploy-check",
			SkillMd: "---\nname: deploy-check\ndescription: Updated deploy check\n---\n# Deploy v3\n",
			BundledFiles: []*v1.SkillFile{
				{RelPath: "scripts/v3.sh", Content: []byte("#!/bin/sh\necho v3\n"), Executable: true},
			},
		},
	}))
	if err != nil {
		t.Fatalf("UpsertSkill replace bundled: %v", err)
	}
	if len(replaced.Msg.Skill.BundledFiles) != 1 || replaced.Msg.Skill.BundledFiles[0].RelPath != "scripts/v3.sh" || !replaced.Msg.Skill.BundledFiles[0].Executable {
		t.Fatalf("unexpected replaced bundled files: %+v", replaced.Msg.Skill.BundledFiles)
	}

	// 5. Global skill with same name `deploy-check` + separate global skill `lint-check`.
	globalDup, err := cat.UpsertSkill(ctx, connect.NewRequest(&v1.UpsertSkillRequest{
		ProjectId: "p1",
		Skill: &v1.SkillBundle{
			Scope:   "global",
			SkillMd: "---\nname: deploy-check\ndescription: Global deploy fallback\n---\nGLOBAL\n",
		},
	}))
	if err != nil {
		t.Fatalf("UpsertSkill global dup: %v", err)
	}
	globalLint, err := cat.UpsertSkill(ctx, connect.NewRequest(&v1.UpsertSkillRequest{
		ProjectId: "",
		Skill: &v1.SkillBundle{
			Scope:   "global",
			SkillMd: "---\nname: lint-check\ndescription: Global lint\n---\nLINT\n",
		},
	}))
	if err != nil {
		t.Fatalf("UpsertSkill global lint: %v", err)
	}

	// F09 priority: resolveSkills prefers project over global for `deploy-check`, keeps `lint-check`.
	resolvedDefault, err := execSvc.resolveSkills(ctx, "p1", &v1.SubmitTurnRequest{}, nil)
	if err != nil {
		t.Fatalf("resolveSkills default: %v", err)
	}
	if len(resolvedDefault) != 2 {
		t.Fatalf("expected 2 deduplicated skills, got %d: %+v", len(resolvedDefault), resolvedDefault)
	}
	for _, s := range resolvedDefault {
		if s.Name == "deploy-check" && s.Scope != "project" {
			t.Fatalf("expected project scope to override global for deploy-check, got %+v", s)
		}
	}

	// F10 per-turn selection override: select only globalLint, or empty set.
	onlyLint, err := execSvc.resolveSkills(ctx, "p1", &v1.SubmitTurnRequest{
		UseSkillIdsOverride: true,
		SkillIdsOverride:    []string{globalLint.Msg.Skill.Id},
	}, nil)
	if err != nil || len(onlyLint) != 1 || onlyLint[0].Id != globalLint.Msg.Skill.Id {
		t.Fatalf("expected only lint-check on turn override, got %+v (err=%v)", onlyLint, err)
	}
	noneSelected, err := execSvc.resolveSkills(ctx, "p1", &v1.SubmitTurnRequest{
		UseSkillIdsOverride: true,
		SkillIdsOverride:    nil,
	}, nil)
	if err != nil || len(noneSelected) != 0 {
		t.Fatalf("expected 0 skills on empty turn override, got %+v (err=%v)", noneSelected, err)
	}

	// 6. DeleteSkill rejects empty ID and removes target skill.
	if _, err := cat.DeleteSkill(ctx, connect.NewRequest(&v1.DeleteSkillRequest{SkillId: ""})); err == nil {
		t.Fatalf("expected error deleting empty skill_id")
	}
	if _, err := cat.DeleteSkill(ctx, connect.NewRequest(&v1.DeleteSkillRequest{SkillId: globalDup.Msg.Skill.Id})); err != nil {
		t.Fatalf("DeleteSkill: %v", err)
	}
	listed, err := cat.ListSkills(ctx, connect.NewRequest(&v1.ListSkillsRequest{ProjectId: "p1"}))
	if err != nil {
		t.Fatalf("ListSkills: %v", err)
	}
	for _, s := range listed.Msg.Skills {
		if s.Id == globalDup.Msg.Skill.Id {
			t.Fatalf("deleted skill still present in ListSkills")
		}
	}
}
