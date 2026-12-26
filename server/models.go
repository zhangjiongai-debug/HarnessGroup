package main

import (
	"bytes"
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"net/url"
	"strconv"
	"strings"
	"time"

	"github.com/google/uuid"
)

const (
	kindUnspecified      = "PROVIDER_KIND_UNSPECIFIED"
	kindOpenAICompatible = "PROVIDER_KIND_OPENAI_COMPATIBLE"
	kindOpenAIResponses  = "PROVIDER_KIND_OPENAI_RESPONSES"
	kindAnthropic        = "PROVIDER_KIND_ANTHROPIC"
	kindChatGPT          = "PROVIDER_KIND_CHATGPT"
	kindGemini           = "PROVIDER_KIND_GEMINI"

	effortUnspecified = "REASONING_EFFORT_UNSPECIFIED"
	effortMinimal     = "REASONING_EFFORT_MINIMAL"
	effortLow         = "REASONING_EFFORT_LOW"
	effortMedium      = "REASONING_EFFORT_MEDIUM"
	effortHigh        = "REASONING_EFFORT_HIGH"

	chatGPTAPIBase = "https://api.openai.com/v1"
	geminiAPIBase  = "https://generativelanguage.googleapis.com/v1beta"
)

var errModelNotFound = errors.New("model profile not found")

func normalizeProviderKind(v any) string {
	switch x := v.(type) {
	case string:
		s := strings.TrimSpace(x)
		switch s {
		case kindOpenAICompatible, kindOpenAIResponses, kindAnthropic, kindChatGPT, kindGemini, kindUnspecified:
			return s
		case "1":
			return kindOpenAICompatible
		case "2":
			return kindOpenAIResponses
		case "3":
			return kindAnthropic
		case "4":
			return kindChatGPT
		case "5":
			return kindGemini
		}
	case float64:
		switch int(x) {
		case 1:
			return kindOpenAICompatible
		case 2:
			return kindOpenAIResponses
		case 3:
			return kindAnthropic
		case 4:
			return kindChatGPT
		case 5:
			return kindGemini
		}
	}
	return kindUnspecified
}

func normalizeReasoningEffort(v any) string {
	switch x := v.(type) {
	case string:
		s := strings.TrimSpace(x)
		switch s {
		case effortUnspecified, effortMinimal, effortLow, effortMedium, effortHigh:
			return s
		case "0":
			return effortUnspecified
		case "1":
			return effortMinimal
		case "2":
			return effortLow
		case "3":
			return effortMedium
		case "4":
			return effortHigh
		}
	case float64:
		switch int(x) {
		case 0:
			return effortUnspecified
		case 1:
			return effortMinimal
		case 2:
			return effortLow
		case 3:
			return effortMedium
		case 4:
			return effortHigh
		}
	}
	return ""
}

// ModelProfileData matches ConnectRPC JSON (camelCase) while decoding both camelCase and proto snake_case.
type ModelProfileData struct {
	ID                        string            `json:"id,omitempty"`
	Name                      string            `json:"name,omitempty"`
	Kind                      string            `json:"kind,omitempty"`
	BaseURL                   string            `json:"baseUrl,omitempty"`
	Model                     string            `json:"model,omitempty"`
	HasAPIKey                 bool              `json:"hasApiKey,omitempty"`
	MaskedAPIKey              string            `json:"maskedApiKey,omitempty"`
	MaxTokens                 int32             `json:"maxTokens,omitempty"`
	Temperature               *float64          `json:"temperature,omitempty"`
	Stream                    bool              `json:"stream,omitempty"`
	UseMaxCompletionTokens    bool              `json:"useMaxCompletionTokens,omitempty"`
	ExtraHeaders              map[string]string `json:"extraHeaders,omitempty"`
	ReasoningEffort           string            `json:"reasoningEffort,omitempty"`
	IsDefault                 bool              `json:"isDefault,omitempty"`
	OAuthConnected            bool              `json:"oauthConnected,omitempty"`
	OAuthEmail                string            `json:"oauthEmail,omitempty"`
	OAuthPlanUsageEnabled     bool              `json:"oauthPlanUsageEnabled,omitempty"`
	OAuthExpiresAtUnixMs      int64             `json:"oauthExpiresAtUnixMs,omitempty"`
	OAuthReauthRequired       bool              `json:"oauthReauthRequired,omitempty"`
	CompactionModel           string            `json:"compactionModel,omitempty"`
	CompactionReasoningEffort *string           `json:"compactionReasoningEffort,omitempty"`
	ReasoningLevel            string            `json:"reasoningLevel,omitempty"`
	CompactionReasoningLevel  string            `json:"compactionReasoningLevel,omitempty"`
	SubagentLightModel        string            `json:"subagentLightModel,omitempty"`
}

func (m ModelProfileData) Clone() ModelProfileData {
	out := m
	if m.Temperature != nil {
		t := *m.Temperature
		out.Temperature = &t
	}
	if m.CompactionReasoningEffort != nil {
		c := *m.CompactionReasoningEffort
		out.CompactionReasoningEffort = &c
	}
	if len(m.ExtraHeaders) > 0 {
		out.ExtraHeaders = make(map[string]string, len(m.ExtraHeaders))
		for k, v := range m.ExtraHeaders {
			out.ExtraHeaders[k] = v
		}
	} else {
		out.ExtraHeaders = nil
	}
	return out
}

func (m *ModelProfileData) UnmarshalJSON(data []byte) error {
	var raw map[string]any
	if err := json.Unmarshal(data, &raw); err != nil {
		return err
	}
	pick := func(keys ...string) (any, bool) {
		for _, k := range keys {
			if v, ok := raw[k]; ok && v != nil {
				return v, true
			}
		}
		return nil, false
	}
	str := func(keys ...string) string {
		if v, ok := pick(keys...); ok {
			if s, ok := v.(string); ok {
				return s
			}
		}
		return ""
	}
	boolean := func(keys ...string) bool {
		if v, ok := pick(keys...); ok {
			switch b := v.(type) {
			case bool:
				return b
			case float64:
				return b != 0
			}
		}
		return false
	}
	int64Val := func(keys ...string) int64 {
		if v, ok := pick(keys...); ok {
			switch n := v.(type) {
			case float64:
				return int64(n)
			case string:
				parsed, _ := strconv.ParseInt(strings.TrimSpace(n), 10, 64)
				return parsed
			}
		}
		return 0
	}

	var out ModelProfileData
	out.ID = str("id")
	out.Name = str("name")
	if v, ok := pick("kind"); ok {
		out.Kind = normalizeProviderKind(v)
	}
	out.BaseURL = str("baseUrl", "base_url")
	out.Model = str("model")
	out.HasAPIKey = boolean("hasApiKey", "has_api_key")
	out.MaskedAPIKey = str("maskedApiKey", "masked_api_key")
	out.MaxTokens = int32(int64Val("maxTokens", "max_tokens"))
	if v, ok := pick("temperature"); ok {
		switch n := v.(type) {
		case float64:
			t := n
			out.Temperature = &t
		case string:
			if parsed, err := strconv.ParseFloat(strings.TrimSpace(n), 64); err == nil {
				out.Temperature = &parsed
			}
		}
	}
	out.Stream = boolean("stream")
	out.UseMaxCompletionTokens = boolean("useMaxCompletionTokens", "use_max_completion_tokens")
	if v, ok := pick("extraHeaders", "extra_headers"); ok {
		if hm, ok := v.(map[string]any); ok && len(hm) > 0 {
			out.ExtraHeaders = make(map[string]string, len(hm))
			for k, val := range hm {
				if sv, ok := val.(string); ok {
					out.ExtraHeaders[k] = sv
				}
			}
		}
	}
	if v, ok := pick("reasoningEffort", "reasoning_effort"); ok {
		eff := normalizeReasoningEffort(v)
		if eff != "" && eff != effortUnspecified {
			out.ReasoningEffort = eff
		}
	}
	out.IsDefault = boolean("isDefault", "is_default")
	out.OAuthConnected = boolean("oauthConnected", "oauth_connected")
	out.OAuthEmail = str("oauthEmail", "oauth_email")
	out.OAuthPlanUsageEnabled = boolean("oauthPlanUsageEnabled", "oauth_plan_usage_enabled")
	out.OAuthExpiresAtUnixMs = int64Val("oauthExpiresAtUnixMs", "oauth_expires_at_unix_ms")
	out.OAuthReauthRequired = boolean("oauthReauthRequired", "oauth_reauth_required")
	out.CompactionModel = str("compactionModel", "compaction_model")
	if v, ok := pick("compactionReasoningEffort", "compaction_reasoning_effort"); ok {
		if eff := normalizeReasoningEffort(v); eff != "" {
			out.CompactionReasoningEffort = &eff
		}
	}
	out.ReasoningLevel = str("reasoningLevel", "reasoning_level")
	out.CompactionReasoningLevel = str("compactionReasoningLevel", "compaction_reasoning_level")
	out.SubagentLightModel = str("subagentLightModel", "subagent_light_model")
	*m = out
	return nil
}

type StoredServerProfile struct {
	Profile          ModelProfileData
	EncryptedAPIKey  string
	EncryptedBilling string
}

type StoredServerOAuth struct {
	ProfileID             string
	EncryptedCredential   string
	EncryptedRegistration string
}

type ModelBundleItem struct {
	Profile           ModelProfileData `json:"profile"`
	APIKey            string           `json:"apiKey,omitempty"`
	Billing           string           `json:"billing,omitempty"`
	OAuthCredential   string           `json:"oauthCredential,omitempty"`
	OAuthRegistration string           `json:"oauthRegistration,omitempty"`
}

type ModelBundle struct {
	Revision int64             `json:"revision"`
	HostID   string            `json:"hostId,omitempty"`
	Models   []ModelBundleItem `json:"models"`
}

type ServerApp struct {
	db             *sql.DB
	vault          *Vault
	oauth          *ServerOAuthManager
	providerClient *http.Client
	notifyClient   *http.Client
	disableNotify  bool
}

func newServerApp(db *sql.DB, vault *Vault) *ServerApp {
	client := catalogHTTPClient("")
	transport := client.Transport.(*http.Transport)
	transport.ResponseHeaderTimeout = 50 * time.Second
	transport.IdleConnTimeout = 60 * time.Second

	app := &ServerApp{
		db:             db,
		vault:          vault,
		providerClient: client,
		notifyClient:   &http.Client{Timeout: 3 * time.Second},
	}
	app.oauth = newServerOAuthManager(app)
	return app
}

func initModelSchemaAndSeed(db *sql.DB) error {
	_, err := db.Exec(`
CREATE TABLE IF NOT EXISTS model_profiles (
  id TEXT PRIMARY KEY NOT NULL,
  proto_json TEXT NOT NULL,
  encrypted_api_key TEXT NOT NULL DEFAULT '',
  encrypted_billing TEXT NOT NULL DEFAULT '',
  is_default INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS chatgpt_oauth (
  profile_id TEXT PRIMARY KEY NOT NULL,
  encrypted_credential TEXT NOT NULL DEFAULT '',
  encrypted_registration TEXT NOT NULL DEFAULT '',
  updated_at_ms INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS app_meta (
  key TEXT PRIMARY KEY NOT NULL,
  value TEXT NOT NULL
);`)
	if err != nil {
		return err
	}
	var seeded string
	err = db.QueryRow(`SELECT value FROM app_meta WHERE key = 'models.seeded'`).Scan(&seeded)
	if errors.Is(err, sql.ErrNoRows) {
		var count int
		if err := db.QueryRow(`SELECT COUNT(*) FROM model_profiles`).Scan(&count); err != nil {
			return err
		}
		if count == 0 {
			presets := []ModelProfileData{
				{
					ID:        "deepseek-chat",
					Name:      "DeepSeek Chat",
					Kind:      kindOpenAICompatible,
					BaseURL:   "https://api.deepseek.com/v1",
					Model:     "deepseek-chat",
					Stream:    true,
					IsDefault: true,
				},
				{
					ID:      "openai-responses",
					Name:    "OpenAI GPT-4.1 (Responses)",
					Kind:    kindOpenAIResponses,
					BaseURL: "https://api.openai.com/v1",
					Model:   "gpt-4.1",
					Stream:  true,
				},
				{
					ID:      "claude-sonnet",
					Name:    "Anthropic Claude Sonnet",
					Kind:    kindAnthropic,
					BaseURL: "https://api.anthropic.com",
					Model:   "claude-sonnet-4-5",
					Stream:  true,
				},
			}
			for _, p := range presets {
				raw, err := json.Marshal(p)
				if err != nil {
					return err
				}
				def := 0
				if p.IsDefault {
					def = 1
				}
				if _, err := db.Exec(`INSERT INTO model_profiles(id, proto_json, encrypted_api_key, encrypted_billing, is_default) VALUES(?, ?, '', '', ?)`, p.ID, string(raw), def); err != nil {
					return err
				}
			}
		}
		if _, err := db.Exec(`INSERT INTO app_meta(key, value) VALUES('models.seeded', '1') ON CONFLICT(key) DO UPDATE SET value='1'`); err != nil {
			return err
		}
		if _, err := db.Exec(`INSERT INTO app_meta(key, value) VALUES('models.revision', '1') ON CONFLICT(key) DO NOTHING`); err != nil {
			return err
		}
	} else if err != nil {
		return err
	}
	return nil
}

func (a *ServerApp) getMeta(ctx context.Context, key string) (string, error) {
	var val string
	err := a.db.QueryRowContext(ctx, `SELECT value FROM app_meta WHERE key = ?`, key).Scan(&val)
	return val, err
}

func (a *ServerApp) setMeta(ctx context.Context, key, value string) error {
	_, err := a.db.ExecContext(ctx, `INSERT INTO app_meta(key, value) VALUES(?, ?) ON CONFLICT(key) DO UPDATE SET value=excluded.value`, key, value)
	return err
}

func bumpRevisionTx(ctx context.Context, tx *sql.Tx) (int64, error) {
	var curStr string
	var cur int64
	if err := tx.QueryRowContext(ctx, `SELECT value FROM app_meta WHERE key = 'models.revision'`).Scan(&curStr); err == nil {
		cur, _ = strconv.ParseInt(curStr, 10, 64)
	}
	next := cur + 1
	_, err := tx.ExecContext(ctx, `INSERT INTO app_meta(key, value) VALUES('models.revision', ?) ON CONFLICT(key) DO UPDATE SET value=excluded.value`, strconv.FormatInt(next, 10))
	return next, err
}

func (a *ServerApp) currentRevision(ctx context.Context) int64 {
	if s, err := a.getMeta(ctx, "models.revision"); err == nil {
		if n, e := strconv.ParseInt(s, 10, 64); e == nil && n > 0 {
			return n
		}
	}
	return 1
}

func (a *ServerApp) getModelProfile(ctx context.Context, id string) (*StoredServerProfile, error) {
	var raw, enc, billing string
	err := a.db.QueryRowContext(ctx, `SELECT proto_json, encrypted_api_key, encrypted_billing FROM model_profiles WHERE id = ?`, id).Scan(&raw, &enc, &billing)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, errModelNotFound
	}
	if err != nil {
		return nil, err
	}
	var p ModelProfileData
	if err := json.Unmarshal([]byte(raw), &p); err != nil {
		return nil, err
	}
	p.HasAPIKey = enc != ""
	return &StoredServerProfile{Profile: p, EncryptedAPIKey: enc, EncryptedBilling: billing}, nil
}

func (a *ServerApp) listModelProfiles(ctx context.Context) ([]ModelProfileData, error) {
	rows, err := a.db.QueryContext(ctx, `SELECT proto_json, encrypted_api_key FROM model_profiles ORDER BY is_default DESC, id ASC`)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	out := []ModelProfileData{}
	for rows.Next() {
		var raw, enc string
		if err := rows.Scan(&raw, &enc); err != nil {
			return nil, err
		}
		var p ModelProfileData
		if err := json.Unmarshal([]byte(raw), &p); err != nil {
			return nil, err
		}
		p.HasAPIKey = enc != ""
		out = append(out, p)
	}
	return out, rows.Err()
}

func (a *ServerApp) upsertModelProfile(ctx context.Context, prof ModelProfileData, rawAPIKey *string) (ModelProfileData, error) {
	clone := prof.Clone()
	if clone.Kind == "" {
		clone.Kind = kindOpenAICompatible
	}
	if clone.Kind == kindChatGPT {
		if strings.TrimSpace(clone.BaseURL) == "" {
			clone.BaseURL = chatGPTAPIBase
		}
		clone.Stream = true
	} else if clone.Kind == kindGemini && strings.TrimSpace(clone.BaseURL) == "" {
		clone.BaseURL = geminiAPIBase
	}

	var existing *StoredServerProfile
	if strings.TrimSpace(clone.ID) != "" {
		ex, err := a.getModelProfile(ctx, clone.ID)
		if err != nil && !errors.Is(err, errModelNotFound) {
			return ModelProfileData{}, errors.New("读取模型配置失败")
		}
		existing = ex
	}
	// Never reuse a stored secret on a different origin.
	if existing != nil && rawAPIKey == nil && existing.EncryptedAPIKey != "" {
		before, e1 := url.Parse(strings.TrimSpace(existing.Profile.BaseURL))
		after, e2 := url.Parse(strings.TrimSpace(clone.BaseURL))
		if e1 != nil || e2 != nil || before.Scheme != after.Scheme || !strings.EqualFold(before.Host, after.Host) {
			return ModelProfileData{}, errOriginChanged
		}
	}

	if strings.TrimSpace(clone.ID) == "" {
		clone.ID = uuid.NewString()
	}
	encKey := ""
	encBilling := ""
	if existing != nil {
		encKey = existing.EncryptedAPIKey
		if rawAPIKey == nil {
			clone.MaskedAPIKey = existing.Profile.MaskedAPIKey
		}
		if existing.Profile.BaseURL == clone.BaseURL && existing.Profile.Kind == clone.Kind {
			encBilling = existing.EncryptedBilling
		}
		clone.OAuthConnected = existing.Profile.OAuthConnected
		clone.OAuthEmail = existing.Profile.OAuthEmail
		clone.OAuthPlanUsageEnabled = existing.Profile.OAuthPlanUsageEnabled
		clone.OAuthExpiresAtUnixMs = existing.Profile.OAuthExpiresAtUnixMs
		clone.OAuthReauthRequired = existing.Profile.OAuthReauthRequired
	}
	if rawAPIKey != nil {
		enc, err := a.vault.Encrypt(*rawAPIKey)
		if err != nil {
			return ModelProfileData{}, err
		}
		encKey = enc
		clone.MaskedAPIKey = maskSecret(*rawAPIKey)
	}
	clone.HasAPIKey = encKey != ""

	tx, err := a.db.BeginTx(ctx, nil)
	if err != nil {
		return ModelProfileData{}, err
	}
	defer tx.Rollback()

	if clone.IsDefault {
		if err := clearOtherDefaultsTx(ctx, tx, clone.ID); err != nil {
			return ModelProfileData{}, err
		}
	}

	raw, err := json.Marshal(clone)
	if err != nil {
		return ModelProfileData{}, err
	}
	defInt := 0
	if clone.IsDefault {
		defInt = 1
	}
	if _, err := tx.ExecContext(ctx,
		`INSERT INTO model_profiles(id, proto_json, encrypted_api_key, encrypted_billing, is_default)
		 VALUES(?, ?, ?, ?, ?)
		 ON CONFLICT(id) DO UPDATE SET proto_json=excluded.proto_json, encrypted_api_key=excluded.encrypted_api_key, encrypted_billing=excluded.encrypted_billing, is_default=excluded.is_default`,
		clone.ID, string(raw), encKey, encBilling, defInt,
	); err != nil {
		return ModelProfileData{}, err
	}
	if _, err := bumpRevisionTx(ctx, tx); err != nil {
		return ModelProfileData{}, err
	}
	if err := tx.Commit(); err != nil {
		return ModelProfileData{}, err
	}
	a.notifyControlsAsync()
	return clone, nil
}

var errOriginChanged = errors.New("更换模型服务地址时请提供新地址对应的密钥")

func clearOtherDefaultsTx(ctx context.Context, tx *sql.Tx, keepID string) error {
	rows, err := tx.QueryContext(ctx, `SELECT id, proto_json FROM model_profiles WHERE is_default = 1 AND id != ?`, keepID)
	if err != nil {
		return err
	}
	type upd struct{ id, raw string }
	var updates []upd
	for rows.Next() {
		var oid, oraw string
		if rows.Scan(&oid, &oraw) == nil {
			var op ModelProfileData
			if json.Unmarshal([]byte(oraw), &op) == nil {
				op.IsDefault = false
				if nraw, e := json.Marshal(op); e == nil {
					updates = append(updates, upd{oid, string(nraw)})
				}
			}
		}
	}
	rows.Close()
	for _, u := range updates {
		if _, err := tx.ExecContext(ctx, `UPDATE model_profiles SET proto_json = ?, is_default = 0 WHERE id = ?`, u.raw, u.id); err != nil {
			return err
		}
	}
	return nil
}

func (a *ServerApp) updateModelProfileOAuthStatus(
	ctx context.Context,
	profileID string,
	connected bool,
	email string,
	planUsageEnabled bool,
	expiresAtUnixMs int64,
	reauthRequired bool,
) (ModelProfileData, error) {
	stored, err := a.getModelProfile(ctx, profileID)
	if err != nil {
		return ModelProfileData{}, err
	}
	clone := stored.Profile.Clone()
	clone.OAuthConnected = connected
	clone.OAuthEmail = email
	clone.OAuthPlanUsageEnabled = planUsageEnabled
	clone.OAuthExpiresAtUnixMs = expiresAtUnixMs
	clone.OAuthReauthRequired = reauthRequired
	raw, err := json.Marshal(clone)
	if err != nil {
		return ModelProfileData{}, err
	}
	tx, err := a.db.BeginTx(ctx, nil)
	if err != nil {
		return ModelProfileData{}, err
	}
	defer tx.Rollback()
	if _, err := tx.ExecContext(ctx, `UPDATE model_profiles SET proto_json = ? WHERE id = ?`, string(raw), profileID); err != nil {
		return ModelProfileData{}, err
	}
	if _, err := bumpRevisionTx(ctx, tx); err != nil {
		return ModelProfileData{}, err
	}
	if err := tx.Commit(); err != nil {
		return ModelProfileData{}, err
	}
	a.notifyControlsAsync()
	return clone, nil
}

func (a *ServerApp) deleteModelProfile(ctx context.Context, profileID string) error {
	tx, err := a.db.BeginTx(ctx, nil)
	if err != nil {
		return err
	}
	defer tx.Rollback()
	_, _ = tx.ExecContext(ctx, `DELETE FROM chatgpt_oauth WHERE profile_id = ?`, profileID)
	if _, err := tx.ExecContext(ctx, `DELETE FROM model_profiles WHERE id = ?`, profileID); err != nil {
		return err
	}
	if _, err := bumpRevisionTx(ctx, tx); err != nil {
		return err
	}
	if err := tx.Commit(); err != nil {
		return err
	}
	a.notifyControlsAsync()
	return nil
}

func (a *ServerApp) setProfileBilling(ctx context.Context, profileID, baseURL, encrypted string) error {
	stored, err := a.getModelProfile(ctx, profileID)
	if err != nil {
		return err
	}
	if stored.Profile.BaseURL != baseURL {
		return errModelNotFound
	}
	tx, err := a.db.BeginTx(ctx, nil)
	if err != nil {
		return err
	}
	defer tx.Rollback()
	res, err := tx.ExecContext(ctx, `UPDATE model_profiles SET encrypted_billing = ? WHERE id = ?`, encrypted, profileID)
	if err != nil {
		return err
	}
	if n, _ := res.RowsAffected(); n != 1 {
		return errModelNotFound
	}
	if _, err := bumpRevisionTx(ctx, tx); err != nil {
		return err
	}
	if err := tx.Commit(); err != nil {
		return err
	}
	a.notifyControlsAsync()
	return nil
}

func (a *ServerApp) getChatGPTOAuth(ctx context.Context, profileID string) (*StoredServerOAuth, error) {
	var encCred, encReg string
	err := a.db.QueryRowContext(ctx, `SELECT encrypted_credential, encrypted_registration FROM chatgpt_oauth WHERE profile_id = ?`, profileID).Scan(&encCred, &encReg)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, errModelNotFound
	}
	if err != nil {
		return nil, err
	}
	return &StoredServerOAuth{ProfileID: profileID, EncryptedCredential: encCred, EncryptedRegistration: encReg}, nil
}

func (a *ServerApp) saveChatGPTOAuthCredential(ctx context.Context, profileID, encryptedCredential string) error {
	now := time.Now().UnixMilli()
	_, err := a.db.ExecContext(ctx,
		`INSERT INTO chatgpt_oauth(profile_id, encrypted_credential, encrypted_registration, updated_at_ms)
		 VALUES(?, ?, '', ?)
		 ON CONFLICT(profile_id) DO UPDATE SET encrypted_credential=excluded.encrypted_credential, updated_at_ms=excluded.updated_at_ms`,
		profileID, encryptedCredential, now,
	)
	return err
}

func (a *ServerApp) deleteChatGPTOAuthCredential(ctx context.Context, profileID string) error {
	now := time.Now().UnixMilli()
	_, err := a.db.ExecContext(ctx, `UPDATE chatgpt_oauth SET encrypted_credential = '', updated_at_ms = ? WHERE profile_id = ?`, now, profileID)
	return err
}

func (a *ServerApp) saveChatGPTOAuthRegistration(ctx context.Context, profileID, encryptedRegistration string) error {
	now := time.Now().UnixMilli()
	_, err := a.db.ExecContext(ctx,
		`INSERT INTO chatgpt_oauth(profile_id, encrypted_credential, encrypted_registration, updated_at_ms)
		 VALUES(?, '', ?, ?)
		 ON CONFLICT(profile_id) DO UPDATE SET encrypted_registration=excluded.encrypted_registration, updated_at_ms=excluded.updated_at_ms`,
		profileID, encryptedRegistration, now,
	)
	return err
}

// exportModelBundle loads the complete model state from server.db for harness-control startup/reload.
func (a *ServerApp) exportModelBundle(ctx context.Context) (*ModelBundle, error) {
	rows, err := a.db.QueryContext(ctx, `SELECT id, proto_json, encrypted_api_key, encrypted_billing FROM model_profiles ORDER BY is_default DESC, id ASC`)
	if err != nil {
		return nil, err
	}
	defer rows.Close()

	type rowItem struct {
		id      string
		prof    ModelProfileData
		encKey  string
		encBill string
	}
	var list []rowItem
	for rows.Next() {
		var id, raw, encKey, encBill string
		if err := rows.Scan(&id, &raw, &encKey, &encBill); err != nil {
			return nil, err
		}
		var p ModelProfileData
		if err := json.Unmarshal([]byte(raw), &p); err != nil {
			return nil, err
		}
		p.HasAPIKey = encKey != ""
		list = append(list, rowItem{id: id, prof: p, encKey: encKey, encBill: encBill})
	}
	if err := rows.Err(); err != nil {
		return nil, err
	}

	oauthMap := make(map[string]StoredServerOAuth)
	oRows, err := a.db.QueryContext(ctx, `SELECT profile_id, encrypted_credential, encrypted_registration FROM chatgpt_oauth`)
	if err == nil {
		defer oRows.Close()
		for oRows.Next() {
			var pid, ec, er string
			if oRows.Scan(&pid, &ec, &er) == nil {
				oauthMap[pid] = StoredServerOAuth{ProfileID: pid, EncryptedCredential: ec, EncryptedRegistration: er}
			}
		}
	}

	items := make([]ModelBundleItem, 0, len(list))
	for _, r := range list {
		apiKey, err := a.vault.Decrypt(r.encKey)
		if err != nil {
			return nil, fmt.Errorf("decrypt api key for %s: %w", r.id, err)
		}
		billing, err := a.vault.Decrypt(r.encBill)
		if err != nil {
			return nil, fmt.Errorf("decrypt billing for %s: %w", r.id, err)
		}
		var oauthCred, oauthReg string
		if rec, ok := oauthMap[r.id]; ok {
			oauthCred, err = a.vault.Decrypt(rec.EncryptedCredential)
			if err != nil {
				return nil, fmt.Errorf("decrypt oauth credential for %s: %w", r.id, err)
			}
			oauthReg, err = a.vault.Decrypt(rec.EncryptedRegistration)
			if err != nil {
				return nil, fmt.Errorf("decrypt oauth registration for %s: %w", r.id, err)
			}
		}
		items = append(items, ModelBundleItem{
			Profile:           r.prof,
			APIKey:            apiKey,
			Billing:           billing,
			OAuthCredential:   oauthCred,
			OAuthRegistration: oauthReg,
		})
	}

	hostID, _ := a.getMeta(ctx, chatGPTHostIDMetaKey)
	return &ModelBundle{
		Revision: a.currentRevision(ctx),
		HostID:   hostID,
		Models:   items,
	}, nil
}

type ImportModelsResult struct {
	MigratedCount    int                `json:"migratedCount"`
	CredentialsCount int                `json:"credentialsCount"`
	Profiles         []ModelProfileData `json:"profiles"`
}

// importModelBundle atomically migrates model profiles and credentials from a control export into server.db.
func (a *ServerApp) importModelBundle(ctx context.Context, bundle ModelBundle) (*ImportModelsResult, error) {
	tx, err := a.db.BeginTx(ctx, nil)
	if err != nil {
		return nil, err
	}
	defer tx.Rollback()

	if strings.HasPrefix(strings.TrimSpace(bundle.HostID), "urn:uuid:") {
		var existingHost string
		if err := tx.QueryRowContext(ctx, `SELECT value FROM app_meta WHERE key = ?`, chatGPTHostIDMetaKey).Scan(&existingHost); errors.Is(err, sql.ErrNoRows) || existingHost == "" {
			if _, err := tx.ExecContext(ctx, `INSERT INTO app_meta(key, value) VALUES(?, ?) ON CONFLICT(key) DO UPDATE SET value=excluded.value`, chatGPTHostIDMetaKey, strings.TrimSpace(bundle.HostID)); err != nil {
				return nil, err
			}
		}
	}

	hasImportedDefault := false
	for _, item := range bundle.Models {
		if item.Profile.IsDefault {
			hasImportedDefault = true
			break
		}
	}
	if hasImportedDefault {
		if err := clearOtherDefaultsTx(ctx, tx, ""); err != nil {
			return nil, err
		}
	}

	migrated := 0
	credsMigrated := 0
	defaultAssigned := false
	now := time.Now().UnixMilli()

	for _, item := range bundle.Models {
		p := item.Profile.Clone()
		if p.Kind == "" {
			p.Kind = kindOpenAICompatible
		}
		if p.Kind == kindChatGPT {
			if strings.TrimSpace(p.BaseURL) == "" {
				p.BaseURL = chatGPTAPIBase
			}
			p.Stream = true
		} else if p.Kind == kindGemini && strings.TrimSpace(p.BaseURL) == "" {
			p.BaseURL = geminiAPIBase
		}
		if strings.TrimSpace(p.ID) == "" {
			p.ID = uuid.NewString()
		}
		if strings.TrimSpace(p.Name) == "" {
			p.Name = p.ID
		}
		if p.IsDefault {
			if defaultAssigned {
				p.IsDefault = false
			} else {
				defaultAssigned = true
			}
		}

		var existRaw, existEncKey, existEncBill string
		var existProf ModelProfileData
		hasExisting := tx.QueryRowContext(ctx, `SELECT proto_json, encrypted_api_key, encrypted_billing FROM model_profiles WHERE id = ?`, p.ID).Scan(&existRaw, &existEncKey, &existEncBill) == nil
		if hasExisting {
			_ = json.Unmarshal([]byte(existRaw), &existProf)
		}

		encKey := ""
		encBill := ""
		hasCred := false

		if strings.TrimSpace(item.APIKey) != "" {
			enc, err := a.vault.Encrypt(item.APIKey)
			if err != nil {
				return nil, err
			}
			encKey = enc
			p.MaskedAPIKey = maskSecret(item.APIKey)
			hasCred = true
		} else if hasExisting && existEncKey != "" && existProf.BaseURL == p.BaseURL && existProf.Kind == p.Kind {
			encKey = existEncKey
			p.MaskedAPIKey = existProf.MaskedAPIKey
		} else {
			p.MaskedAPIKey = ""
		}
		p.HasAPIKey = encKey != ""

		if strings.TrimSpace(item.Billing) != "" {
			enc, err := a.vault.Encrypt(item.Billing)
			if err != nil {
				return nil, err
			}
			encBill = enc
			hasCred = true
		} else if hasExisting && existEncBill != "" && existProf.BaseURL == p.BaseURL && existProf.Kind == p.Kind {
			encBill = existEncBill
		}

		if strings.TrimSpace(item.OAuthCredential) != "" || strings.TrimSpace(item.OAuthRegistration) != "" {
			encCred, err := a.vault.Encrypt(item.OAuthCredential)
			if err != nil {
				return nil, err
			}
			encReg, err := a.vault.Encrypt(item.OAuthRegistration)
			if err != nil {
				return nil, err
			}
			if _, err := tx.ExecContext(ctx,
				`INSERT INTO chatgpt_oauth(profile_id, encrypted_credential, encrypted_registration, updated_at_ms)
				 VALUES(?, ?, ?, ?)
				 ON CONFLICT(profile_id) DO UPDATE SET
				   encrypted_credential = CASE WHEN excluded.encrypted_credential != '' THEN excluded.encrypted_credential ELSE chatgpt_oauth.encrypted_credential END,
				   encrypted_registration = CASE WHEN excluded.encrypted_registration != '' THEN excluded.encrypted_registration ELSE chatgpt_oauth.encrypted_registration END,
				   updated_at_ms = excluded.updated_at_ms`,
				p.ID, encCred, encReg, now,
			); err != nil {
				return nil, err
			}
			if strings.TrimSpace(item.OAuthCredential) != "" {
				var c ChatGPTCredential
				if json.Unmarshal([]byte(item.OAuthCredential), &c) == nil {
					p.OAuthConnected = c.HasUsableTokens()
					p.OAuthEmail = c.Email
					p.OAuthPlanUsageEnabled = c.PlanUsageEnabled()
					if c.ExpiresAt > 0 {
						p.OAuthExpiresAtUnixMs = c.ExpiresAt * 1000
					}
					p.OAuthReauthRequired = false
				}
				hasCred = true
			}
		} else if hasExisting && existProf.OAuthConnected {
			p.OAuthConnected = existProf.OAuthConnected
			p.OAuthEmail = existProf.OAuthEmail
			p.OAuthPlanUsageEnabled = existProf.OAuthPlanUsageEnabled
			p.OAuthExpiresAtUnixMs = existProf.OAuthExpiresAtUnixMs
			p.OAuthReauthRequired = existProf.OAuthReauthRequired
		} else if strings.TrimSpace(item.OAuthCredential) == "" {
			// Do not claim oauthConnected if no OAuth token exists on server.
			p.OAuthConnected = false
			p.OAuthPlanUsageEnabled = false
		}

		raw, err := json.Marshal(p)
		if err != nil {
			return nil, err
		}
		defInt := 0
		if p.IsDefault {
			defInt = 1
		}
		if _, err := tx.ExecContext(ctx,
			`INSERT INTO model_profiles(id, proto_json, encrypted_api_key, encrypted_billing, is_default)
			 VALUES(?, ?, ?, ?, ?)
			 ON CONFLICT(id) DO UPDATE SET proto_json=excluded.proto_json, encrypted_api_key=excluded.encrypted_api_key, encrypted_billing=excluded.encrypted_billing, is_default=excluded.is_default`,
			p.ID, string(raw), encKey, encBill, defInt,
		); err != nil {
			return nil, err
		}
		migrated++
		if hasCred {
			credsMigrated++
		}
	}

	if _, err := bumpRevisionTx(ctx, tx); err != nil {
		return nil, err
	}
	if err := tx.Commit(); err != nil {
		return nil, err
	}
	a.notifyControlsAsync()
	profiles, err := a.listModelProfiles(ctx)
	if err != nil {
		return nil, err
	}
	return &ImportModelsResult{
		MigratedCount:    migrated,
		CredentialsCount: credsMigrated,
		Profiles:         profiles,
	}, nil
}

func (a *ServerApp) notifyControlsAsync() {
	if a.disableNotify {
		return
	}
	rows, err := a.db.Query(`SELECT base_url FROM controls`)
	if err != nil {
		return
	}
	var urls []string
	for rows.Next() {
		var u string
		if rows.Scan(&u) == nil && u != "" {
			urls = append(urls, u)
		}
	}
	rows.Close()
	if len(urls) == 0 {
		return
	}
	go func() {
		for _, base := range urls {
			req, err := http.NewRequest(http.MethodPost, strings.TrimRight(base, "/")+"/api/v1/models/reload", bytes.NewReader([]byte(`{}`)))
			if err != nil {
				continue
			}
			req.Header.Set("Content-Type", "application/json")
			resp, err := a.notifyClient.Do(req)
			if err == nil {
				resp.Body.Close()
			}
		}
	}()
}

// writeConnectError formats ConnectRPC v1 unary JSON error responses.
func writeConnectError(w http.ResponseWriter, status int, code string, err error) {
	msg := "请求失败"
	if err != nil && err.Error() != "" {
		msg = err.Error()
	}
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(map[string]string{
		"code":    code,
		"message": msg,
	})
}
