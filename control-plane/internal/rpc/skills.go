package rpc

import (
	"errors"
	"fmt"
	"path"
	"strings"

	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

const (
	maxSkillBundledFiles     = 64
	maxSkillBundledFileBytes = 2 << 20  // 2 MiB per file
	maxSkillTotalBytes       = 10 << 20 // 10 MiB total
	maxSkillMdBytes          = 1 << 20  // 1 MiB SKILL.md
)

// ValidateSkillName enforces English letters, digits, hyphen and underscore, starting with a letter.
func ValidateSkillName(raw string) (string, error) {
	name := strings.TrimSpace(raw)
	if name == "" {
		return "", errors.New("请填写技能名")
	}
	for i := 0; i < len(name); i++ {
		c := name[i]
		isLetter := (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z')
		isDigit := c >= '0' && c <= '9'
		if i == 0 {
			if !isLetter {
				return "", errors.New("技能名只能用英文字母、数字、连字符和下划线，并以字母开头")
			}
		} else if !isLetter && !isDigit && c != '-' && c != '_' {
			return "", errors.New("技能名只能用英文字母、数字、连字符和下划线，并以字母开头")
		}
	}
	return name, nil
}

// ParseSkillFrontmatter parses YAML frontmatter delimited by leading and closing `---`.
func ParseSkillFrontmatter(text string) (map[string]string, string, bool) {
	lines := strings.Split(strings.ReplaceAll(text, "\r\n", "\n"), "\n")
	if len(lines) == 0 || strings.TrimSpace(lines[0]) != "---" {
		return nil, text, false
	}
	closeIdx := -1
	for i := 1; i < len(lines); i++ {
		if strings.TrimSpace(lines[i]) == "---" {
			closeIdx = i
			break
		}
	}
	if closeIdx == -1 {
		return nil, text, false
	}
	meta := make(map[string]string)
	for _, line := range lines[1:closeIdx] {
		k, v, ok := strings.Cut(line, ":")
		if !ok {
			continue
		}
		key := strings.TrimSpace(k)
		if key == "" {
			continue
		}
		val := strings.TrimSpace(v)
		if len(val) >= 2 && ((val[0] == '"' && val[len(val)-1] == '"') || (val[0] == '\'' && val[len(val)-1] == '\'')) {
			val = val[1 : len(val)-1]
		}
		meta[key] = val
	}
	body := strings.TrimSpace(strings.Join(lines[closeIdx+1:], "\n"))
	return meta, body, true
}

// ValidateSkillMarkdown strictly validates a SKILL.md document with YAML frontmatter.
func ValidateSkillMarkdown(text string) (name string, description string, err error) {
	if strings.TrimSpace(text) == "" {
		return "", "", errors.New("内容不能为空")
	}
	if len(text) > maxSkillMdBytes {
		return "", "", fmt.Errorf("SKILL.md 超过大小上限 (%d bytes)", maxSkillMdBytes)
	}
	lines := strings.Split(strings.ReplaceAll(text, "\r\n", "\n"), "\n")
	if len(lines) == 0 || strings.TrimSpace(lines[0]) != "---" {
		return "", "", errors.New("缺少 YAML 头（文件需以 --- 开头）")
	}
	meta, _, ok := ParseSkillFrontmatter(text)
	if !ok {
		return "", "", errors.New("YAML 头没有结束的 ---")
	}
	rawName := strings.TrimSpace(meta["name"])
	if rawName == "" {
		return "", "", errors.New("头信息里需要 name 字段")
	}
	name, err = ValidateSkillName(rawName)
	if err != nil {
		return "", "", fmt.Errorf("头信息里的 name 无效：%w", err)
	}
	desc := strings.TrimSpace(meta["description"])
	if desc == "" {
		return "", "", errors.New("头信息里需要 description 字段（一句话说明何时使用）")
	}
	return name, desc, nil
}

// SanitizeSkillRelPath normalizes and validates a bundled file relative path.
func SanitizeSkillRelPath(raw string) (string, error) {
	trimmed := strings.TrimSpace(strings.ReplaceAll(raw, "\\", "/"))
	if trimmed == "" {
		return "", errors.New("附属文件路径不能为空")
	}
	if strings.HasPrefix(trimmed, "/") {
		return "", fmt.Errorf("附属文件路径不能为绝对路径: %s", raw)
	}
	for _, seg := range strings.Split(trimmed, "/") {
		if seg == ".." {
			return "", fmt.Errorf("附属文件路径不能包含 ..: %s", raw)
		}
	}
	cleaned := path.Clean(trimmed)
	if cleaned == "." || cleaned == "" || strings.HasPrefix(cleaned, "../") || cleaned == ".." {
		return "", fmt.Errorf("无效的附属文件路径: %s", raw)
	}
	if strings.EqualFold(cleaned, "SKILL.md") {
		return "", errors.New("附属文件路径不能覆盖 SKILL.md")
	}
	return cleaned, nil
}

// ValidateAndNormalizeSkill validates and normalizes a SkillBundle for UpsertSkill (F09/F10).
func ValidateAndNormalizeSkill(projectID string, skill *v1.SkillBundle) error {
	if skill == nil {
		return errors.New("skill is required")
	}
	scope := strings.ToLower(strings.TrimSpace(skill.Scope))
	if scope == "" {
		if strings.TrimSpace(projectID) == "" {
			scope = "global"
		} else {
			scope = "project"
		}
	}
	if scope != "global" && scope != "project" {
		return fmt.Errorf("无效的技能作用域: %s（仅支持 global 或 project）", skill.Scope)
	}
	if scope == "project" && strings.TrimSpace(projectID) == "" {
		return errors.New("项目级技能必须指定 project_id")
	}
	skill.Scope = scope

	if strings.TrimSpace(skill.SkillMd) == "" {
		return errors.New("SKILL.md 内容不能为空")
	}
	if len(skill.SkillMd) > maxSkillMdBytes {
		return fmt.Errorf("SKILL.md 超过大小上限 (%d bytes)", maxSkillMdBytes)
	}

	if strings.HasPrefix(strings.TrimSpace(skill.SkillMd), "---") {
		fmName, fmDesc, err := ValidateSkillMarkdown(skill.SkillMd)
		if err != nil {
			return err
		}
		if strings.TrimSpace(skill.Name) != "" && !strings.EqualFold(strings.TrimSpace(skill.Name), fmName) {
			return fmt.Errorf("技能名 '%s' 与 SKILL.md 头信息中的 name '%s' 不一致", skill.Name, fmName)
		}
		skill.Name = fmName
		skill.Description = fmDesc
	} else {
		validName, err := ValidateSkillName(skill.Name)
		if err != nil {
			return err
		}
		skill.Name = validName
		skill.Description = strings.TrimSpace(skill.Description)
	}

	if len(skill.BundledFiles) > maxSkillBundledFiles {
		return fmt.Errorf("附属文件数量超过上限（最多 %d 个）", maxSkillBundledFiles)
	}
	seenPaths := make(map[string]struct{}, len(skill.BundledFiles))
	totalBytes := 0
	for _, bf := range skill.BundledFiles {
		if bf == nil {
			return errors.New("附属文件条目不能为空")
		}
		clean, err := SanitizeSkillRelPath(bf.RelPath)
		if err != nil {
			return err
		}
		key := strings.ToLower(clean)
		if _, dup := seenPaths[key]; dup {
			return fmt.Errorf("存在重复的附属文件路径: %s", clean)
		}
		seenPaths[key] = struct{}{}
		if len(bf.Content) > maxSkillBundledFileBytes {
			return fmt.Errorf("附属文件 '%s' 超过单文件大小上限 (2 MiB)", clean)
		}
		totalBytes += len(bf.Content)
		if totalBytes > maxSkillTotalBytes {
			return errors.New("附属文件总大小超过上限 (10 MiB)")
		}
		bf.RelPath = clean
	}
	return nil
}
