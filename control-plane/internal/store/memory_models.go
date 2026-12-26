package store

import (
	"context"
	"database/sql"
	"errors"
	"sort"
	"strings"
	"sync"

	"github.com/google/uuid"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"google.golang.org/protobuf/proto"
)

// MemoryModelEntry holds one model profile and its vault-encrypted secrets strictly in control-plane RAM.
type MemoryModelEntry struct {
	Profile          *v1.ModelProfile
	EncryptedApiKey  string
	EncryptedBilling string
}

// MemoryModelReplaceItem is used when loading/syncing the full model bundle from harness-server into memory.
type MemoryModelReplaceItem struct {
	Profile               *v1.ModelProfile
	EncryptedApiKey       string
	EncryptedBilling      string
	EncryptedCredential   string
	EncryptedRegistration string
}

// LegacySQLiteModelRow represents a legacy model row read from an older control.db SQLite file for migration.
type LegacySQLiteModelRow struct {
	Profile               *v1.ModelProfile
	EncryptedApiKey       string
	EncryptedBilling      string
	EncryptedCredential   string
	EncryptedRegistration string
}

// ModelMemorySyncStore is implemented by Store implementations whose model state lives in memory
// and is populated from harness-server, while optionally supporting read-only export of legacy SQLite data.
type ModelMemorySyncStore interface {
	ReplaceAllModelsInMemory(items []MemoryModelReplaceItem, chatGPTHostID string)
	ExportLegacySQLiteModels(ctx context.Context) (rows []LegacySQLiteModelRow, hostID string, hasLegacyTable bool, err error)
}

type MemoryModelStore struct {
	mu           sync.RWMutex
	profiles     map[string]*MemoryModelEntry
	oauth        map[string]*StoredChatGPTOAuth
	chatGPTHost  string
	syncedServer bool
}

func newMemoryModelStore(seedPresets bool) *MemoryModelStore {
	m := &MemoryModelStore{
		profiles: make(map[string]*MemoryModelEntry),
		oauth:    make(map[string]*StoredChatGPTOAuth),
	}
	if seedPresets {
		presets := []*v1.ModelProfile{
			{
				Id:        "deepseek-chat",
				Name:      "DeepSeek Chat",
				Kind:      v1.ProviderKind_PROVIDER_KIND_OPENAI_COMPATIBLE,
				BaseUrl:   "https://api.deepseek.com/v1",
				Model:     "deepseek-chat",
				Stream:    true,
				IsDefault: true,
			},
			{
				Id:      "openai-responses",
				Name:    "OpenAI GPT-4.1 (Responses)",
				Kind:    v1.ProviderKind_PROVIDER_KIND_OPENAI_RESPONSES,
				BaseUrl: "https://api.openai.com/v1",
				Model:   "gpt-4.1",
				Stream:  true,
			},
			{
				Id:      "claude-sonnet",
				Name:    "Anthropic Claude Sonnet",
				Kind:    v1.ProviderKind_PROVIDER_KIND_ANTHROPIC,
				BaseUrl: "https://api.anthropic.com",
				Model:   "claude-sonnet-4-5",
				Stream:  true,
			},
		}
		for _, p := range presets {
			m.profiles[p.Id] = &MemoryModelEntry{Profile: proto.Clone(p).(*v1.ModelProfile)}
		}
	}
	return m
}

func (m *MemoryModelStore) ReplaceAll(items []MemoryModelReplaceItem, chatGPTHostID string) {
	m.mu.Lock()
	defer m.mu.Unlock()
	nextProfiles := make(map[string]*MemoryModelEntry, len(items))
	nextOAuth := make(map[string]*StoredChatGPTOAuth)
	for _, item := range items {
		if item.Profile == nil || strings.TrimSpace(item.Profile.Id) == "" {
			continue
		}
		clone := proto.Clone(item.Profile).(*v1.ModelProfile)
		clone.HasApiKey = item.EncryptedApiKey != ""
		nextProfiles[clone.Id] = &MemoryModelEntry{
			Profile:          clone,
			EncryptedApiKey:  item.EncryptedApiKey,
			EncryptedBilling: item.EncryptedBilling,
		}
		if item.EncryptedCredential != "" || item.EncryptedRegistration != "" {
			nextOAuth[clone.Id] = &StoredChatGPTOAuth{
				ProfileID:             clone.Id,
				EncryptedCredential:   item.EncryptedCredential,
				EncryptedRegistration: item.EncryptedRegistration,
			}
		}
	}
	m.profiles = nextProfiles
	m.oauth = nextOAuth
	if strings.TrimSpace(chatGPTHostID) != "" {
		m.chatGPTHost = strings.TrimSpace(chatGPTHostID)
	}
	m.syncedServer = true
}

func (m *MemoryModelStore) UpsertModelProfile(p *v1.ModelProfile, encryptedApiKey *string) (*v1.ModelProfile, error) {
	m.mu.Lock()
	defer m.mu.Unlock()

	clone := proto.Clone(p).(*v1.ModelProfile)
	if clone.Id == "" {
		clone.Id = uuid.NewString()
	}
	encKey := ""
	encBilling := ""
	if existing, ok := m.profiles[clone.Id]; ok {
		encKey = existing.EncryptedApiKey
		if encryptedApiKey == nil {
			clone.MaskedApiKey = existing.Profile.MaskedApiKey
		}
		if existing.Profile.BaseUrl == clone.BaseUrl && existing.Profile.Kind == clone.Kind {
			encBilling = existing.EncryptedBilling
		}
		clone.OauthConnected = existing.Profile.OauthConnected
		clone.OauthEmail = existing.Profile.OauthEmail
		clone.OauthPlanUsageEnabled = existing.Profile.OauthPlanUsageEnabled
		clone.OauthExpiresAtUnixMs = existing.Profile.OauthExpiresAtUnixMs
		clone.OauthReauthRequired = existing.Profile.OauthReauthRequired
	}
	if encryptedApiKey != nil {
		encKey = *encryptedApiKey
	}
	clone.HasApiKey = encKey != ""

	if clone.IsDefault {
		for id, entry := range m.profiles {
			if id != clone.Id && entry.Profile.IsDefault {
				updated := proto.Clone(entry.Profile).(*v1.ModelProfile)
				updated.IsDefault = false
				entry.Profile = updated
			}
		}
	}

	m.profiles[clone.Id] = &MemoryModelEntry{
		Profile:          proto.Clone(clone).(*v1.ModelProfile),
		EncryptedApiKey:  encKey,
		EncryptedBilling: encBilling,
	}
	return proto.Clone(clone).(*v1.ModelProfile), nil
}

func (m *MemoryModelStore) SetProfileBilling(profileID, baseURL, encrypted string) error {
	m.mu.Lock()
	defer m.mu.Unlock()
	entry, ok := m.profiles[profileID]
	if !ok || entry.Profile.BaseUrl != baseURL {
		return ErrNotFound
	}
	entry.EncryptedBilling = encrypted
	return nil
}

func (m *MemoryModelStore) GetModelProfile(profileID string) (*StoredModelProfile, error) {
	m.mu.RLock()
	defer m.mu.RUnlock()
	entry, ok := m.profiles[profileID]
	if !ok {
		return nil, ErrNotFound
	}
	clone := proto.Clone(entry.Profile).(*v1.ModelProfile)
	clone.HasApiKey = entry.EncryptedApiKey != ""
	return &StoredModelProfile{
		Profile:          clone,
		EncryptedApiKey:  entry.EncryptedApiKey,
		EncryptedBilling: entry.EncryptedBilling,
	}, nil
}

func (m *MemoryModelStore) sortedEntriesLocked() []*MemoryModelEntry {
	list := make([]*MemoryModelEntry, 0, len(m.profiles))
	for _, entry := range m.profiles {
		list = append(list, entry)
	}
	sort.Slice(list, func(i, j int) bool {
		if list[i].Profile.IsDefault != list[j].Profile.IsDefault {
			return list[i].Profile.IsDefault
		}
		return list[i].Profile.Id < list[j].Profile.Id
	})
	return list
}

func (m *MemoryModelStore) GetDefaultModelProfile() (*StoredModelProfile, error) {
	m.mu.RLock()
	defer m.mu.RUnlock()
	list := m.sortedEntriesLocked()
	if len(list) == 0 {
		return nil, ErrNotFound
	}
	first := list[0]
	clone := proto.Clone(first.Profile).(*v1.ModelProfile)
	clone.HasApiKey = first.EncryptedApiKey != ""
	return &StoredModelProfile{
		Profile:          clone,
		EncryptedApiKey:  first.EncryptedApiKey,
		EncryptedBilling: first.EncryptedBilling,
	}, nil
}

func (m *MemoryModelStore) ListModelProfiles() ([]*v1.ModelProfile, error) {
	m.mu.RLock()
	defer m.mu.RUnlock()
	list := m.sortedEntriesLocked()
	out := make([]*v1.ModelProfile, 0, len(list))
	for _, entry := range list {
		clone := proto.Clone(entry.Profile).(*v1.ModelProfile)
		clone.HasApiKey = entry.EncryptedApiKey != ""
		out = append(out, clone)
	}
	return out, nil
}

func (m *MemoryModelStore) UpdateModelProfileOAuthStatus(
	profileID string,
	connected bool,
	email string,
	planUsageEnabled bool,
	expiresAtUnixMs int64,
	reauthRequired bool,
) (*v1.ModelProfile, error) {
	m.mu.Lock()
	defer m.mu.Unlock()
	entry, ok := m.profiles[profileID]
	if !ok {
		return nil, ErrNotFound
	}
	clone := proto.Clone(entry.Profile).(*v1.ModelProfile)
	clone.OauthConnected = connected
	clone.OauthEmail = email
	clone.OauthPlanUsageEnabled = planUsageEnabled
	clone.OauthExpiresAtUnixMs = expiresAtUnixMs
	clone.OauthReauthRequired = reauthRequired
	entry.Profile = clone
	return proto.Clone(clone).(*v1.ModelProfile), nil
}

func (m *MemoryModelStore) DeleteModelProfile(profileID string) error {
	m.mu.Lock()
	defer m.mu.Unlock()
	delete(m.oauth, profileID)
	delete(m.profiles, profileID)
	return nil
}

func (m *MemoryModelStore) GetChatGPTOAuth(profileID string) (*StoredChatGPTOAuth, error) {
	m.mu.RLock()
	defer m.mu.RUnlock()
	rec, ok := m.oauth[profileID]
	if !ok {
		return nil, ErrNotFound
	}
	return &StoredChatGPTOAuth{
		ProfileID:             rec.ProfileID,
		EncryptedCredential:   rec.EncryptedCredential,
		EncryptedRegistration: rec.EncryptedRegistration,
	}, nil
}

func (m *MemoryModelStore) SaveChatGPTOAuthCredential(profileID, encryptedCredential string) error {
	m.mu.Lock()
	defer m.mu.Unlock()
	rec, ok := m.oauth[profileID]
	if !ok {
		rec = &StoredChatGPTOAuth{ProfileID: profileID}
		m.oauth[profileID] = rec
	}
	rec.EncryptedCredential = encryptedCredential
	return nil
}

func (m *MemoryModelStore) DeleteChatGPTOAuthCredential(profileID string) error {
	m.mu.Lock()
	defer m.mu.Unlock()
	if rec, ok := m.oauth[profileID]; ok {
		rec.EncryptedCredential = ""
	}
	return nil
}

func (m *MemoryModelStore) SaveChatGPTOAuthRegistration(profileID, encryptedRegistration string) error {
	m.mu.Lock()
	defer m.mu.Unlock()
	rec, ok := m.oauth[profileID]
	if !ok {
		rec = &StoredChatGPTOAuth{ProfileID: profileID}
		m.oauth[profileID] = rec
	}
	rec.EncryptedRegistration = encryptedRegistration
	return nil
}

func (m *MemoryModelStore) DeleteChatGPTOAuthAll(profileID string) error {
	m.mu.Lock()
	defer m.mu.Unlock()
	delete(m.oauth, profileID)
	return nil
}

func (m *MemoryModelStore) GetChatGPTHostID() (string, bool) {
	m.mu.RLock()
	defer m.mu.RUnlock()
	if m.chatGPTHost == "" {
		return "", false
	}
	return m.chatGPTHost, true
}

func (m *MemoryModelStore) SetChatGPTHostID(id string) {
	m.mu.Lock()
	defer m.mu.Unlock()
	m.chatGPTHost = id
}

// ExportLegacySQLiteModels reads legacy model_profiles and chatgpt_oauth tables from an existing control.db
// (read-only, strictly for migrating historical control model configurations into harness-server).
func (s *SQLiteStore) ExportLegacySQLiteModels(ctx context.Context) ([]LegacySQLiteModelRow, string, bool, error) {
	var tableCount int
	if err := s.db.QueryRowContext(ctx, `SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='model_profiles'`).Scan(&tableCount); err != nil {
		return nil, "", false, err
	}
	if tableCount == 0 {
		return nil, "", false, nil
	}

	// Ensure old databases without encrypted_billing column still scan cleanly.
	hasBillingCol := false
	if colRows, err := s.db.QueryContext(ctx, `PRAGMA table_info(model_profiles)`); err == nil {
		for colRows.Next() {
			var cid, notnull, pk int
			var name, ctype string
			var dflt any
			if colRows.Scan(&cid, &name, &ctype, &notnull, &dflt, &pk) == nil && name == "encrypted_billing" {
				hasBillingCol = true
			}
		}
		colRows.Close()
	}

	oauthMap := make(map[string]StoredChatGPTOAuth)
	var oauthTable int
	if s.db.QueryRowContext(ctx, `SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='chatgpt_oauth'`).Scan(&oauthTable) == nil && oauthTable > 0 {
		if oRows, err := s.db.QueryContext(ctx, `SELECT profile_id, encrypted_credential, encrypted_registration FROM chatgpt_oauth`); err == nil {
			for oRows.Next() {
				var pid, ec, er string
				if oRows.Scan(&pid, &ec, &er) == nil {
					oauthMap[pid] = StoredChatGPTOAuth{
						ProfileID:             pid,
						EncryptedCredential:   ec,
						EncryptedRegistration: er,
					}
				}
			}
			oRows.Close()
		}
	}

	query := `SELECT proto_json, encrypted_api_key, '' FROM model_profiles ORDER BY is_default DESC, id ASC`
	if hasBillingCol {
		query = `SELECT proto_json, encrypted_api_key, encrypted_billing FROM model_profiles ORDER BY is_default DESC, id ASC`
	}
	rows, err := s.db.QueryContext(ctx, query)
	if err != nil {
		return nil, "", true, err
	}
	defer rows.Close()

	var out []LegacySQLiteModelRow
	for rows.Next() {
		var raw, encKey, encBill string
		if err := rows.Scan(&raw, &encKey, &encBill); err != nil {
			return nil, "", true, err
		}
		var p v1.ModelProfile
		if err := pjsonUnmarshal.Unmarshal([]byte(raw), &p); err != nil {
			return nil, "", true, err
		}
		p.HasApiKey = encKey != ""
		rec := oauthMap[p.Id]
		out = append(out, LegacySQLiteModelRow{
			Profile:               &p,
			EncryptedApiKey:       encKey,
			EncryptedBilling:      encBill,
			EncryptedCredential:   rec.EncryptedCredential,
			EncryptedRegistration: rec.EncryptedRegistration,
		})
	}
	if err := rows.Err(); err != nil {
		return nil, "", true, err
	}

	var hostID string
	_ = s.db.QueryRowContext(ctx, `SELECT value FROM app_meta WHERE key = 'chatgpt.extAgentHostID'`).Scan(&hostID)
	if errors.Is(err, sql.ErrNoRows) {
		err = nil
	}
	return out, hostID, true, nil
}
