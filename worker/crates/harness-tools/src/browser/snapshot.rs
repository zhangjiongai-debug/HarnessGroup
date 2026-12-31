use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Compact, model-facing view of a page: numbered interactive elements plus a text excerpt.
/// Refs are stamped into the DOM as `data-hs-ref` by `SNAPSHOT_SCRIPT` and stay valid until the next snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserSnapshot {
    pub url: String,
    pub title: String,
    pub scroll_y: Option<f64>,
    pub scroll_height: Option<f64>,
    pub viewport_height: Option<f64>,
    #[serde(default)]
    pub elements: Vec<BrowserElement>,
    #[serde(default)]
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserElement {
    pub ref_id: i64,
    pub tag: String,
    pub role: Option<String>,
    #[serde(rename = "type")]
    pub input_type: Option<String>,
    #[serde(default)]
    pub text: String,
    pub href: Option<String>,
    pub value: Option<String>,
    pub placeholder: Option<String>,
    pub checked: Option<bool>,
    pub disabled: Option<bool>,
    pub in_view: Option<bool>,
    pub name: Option<String>,
    pub autocomplete: Option<String>,
    #[serde(default)]
    pub x: Option<f64>,
    #[serde(default)]
    pub y: Option<f64>,
}

// Custom alias for JSON field `"ref"` -> `ref_id` via an intermediate wire struct so `BrowserElement`
// stays ergonomic in Rust while matching the JS snapshot output 1:1.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawSnapshot {
    url: String,
    title: String,
    scroll_y: Option<f64>,
    scroll_height: Option<f64>,
    viewport_height: Option<f64>,
    #[serde(default)]
    elements: Vec<RawElement>,
    #[serde(default)]
    text: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawElement {
    #[serde(rename = "ref")]
    ref_id: i64,
    tag: String,
    role: Option<String>,
    #[serde(rename = "type")]
    input_type: Option<String>,
    #[serde(default)]
    text: String,
    href: Option<String>,
    value: Option<String>,
    placeholder: Option<String>,
    checked: Option<bool>,
    disabled: Option<bool>,
    in_view: Option<bool>,
    name: Option<String>,
    autocomplete: Option<String>,
    #[serde(default)]
    x: Option<f64>,
    #[serde(default)]
    y: Option<f64>,
}

impl BrowserSnapshot {
    pub fn parse(raw_json: &str) -> Option<Self> {
        let raw: RawSnapshot = serde_json::from_str(raw_json).ok()?;
        Some(Self {
            url: raw.url,
            title: raw.title,
            scroll_y: raw.scroll_y,
            scroll_height: raw.scroll_height,
            viewport_height: raw.viewport_height,
            elements: raw
                .elements
                .into_iter()
                .map(|e| BrowserElement {
                    ref_id: e.ref_id,
                    tag: e.tag,
                    role: e.role,
                    input_type: e.input_type,
                    text: e.text,
                    href: e.href,
                    value: e.value,
                    placeholder: e.placeholder,
                    checked: e.checked,
                    disabled: e.disabled,
                    in_view: e.in_view,
                    name: e.name,
                    autocomplete: e.autocomplete,
                    x: e.x,
                    y: e.y,
                })
                .collect(),
            text: raw.text,
        })
    }

    pub fn ref_index(&self) -> HashMap<i64, &BrowserElement> {
        let mut map = HashMap::with_capacity(self.elements.len());
        for e in &self.elements {
            map.entry(e.ref_id).or_insert(e);
        }
        map
    }

    pub fn kind(e: &BrowserElement) -> &str {
        if let Some(role) = e.role.as_deref() {
            if !role.is_empty() {
                return role;
            }
        }
        match e.tag.as_str() {
            "a" => "link",
            "button" | "summary" => "button",
            "select" => "combobox",
            "textarea" => "textbox",
            "input" => match e.input_type.as_deref().unwrap_or("text").to_ascii_lowercase().as_str() {
                "checkbox" => "checkbox",
                "radio" => "radio",
                "submit" | "button" | "reset" | "image" => "button",
                "search" => "searchbox",
                "password" => "password",
                _ => "textbox",
            },
            other => other,
        }
    }

    /// Text for the model, capped at `max_chars` (elements first, then visible-text excerpt).
    pub fn format(&self, max_chars: usize) -> String {
        let mut lines = vec![
            format!(
                "页面：{}",
                if self.title.is_empty() {
                    "（无标题）"
                } else {
                    &self.title
                }
            ),
            format!("URL：{}", self.url),
        ];
        if let (Some(y), Some(h), Some(vh)) =
            (self.scroll_y, self.scroll_height, self.viewport_height)
        {
            if h > 0.0 {
                let max_scroll = (h - vh).max(0.0);
                lines.push(format!(
                    "滚动位置：{} / {}（视口高 {}）",
                    y as i64, max_scroll as i64, vh as i64
                ));
            }
        }
        lines.push(if self.elements.is_empty() {
            "未找到可交互元素。".to_string()
        } else {
            "可交互元素（ref 用于 browser_click / browser_type；@(x,y) 为视口中心坐标；↓ 表示在视口外）：".to_string()
        });
        let mut body = lines.join("\n");
        let mut body_chars = body.chars().count();
        let mut omitted = 0usize;
        let elem_budget = max_chars.saturating_sub(300);

        for e in &self.elements {
            let mut line = format!("[{}] {}", e.ref_id, Self::kind(e));
            if !e.text.is_empty() {
                line.push_str(&format!(" \"{}\"", e.text));
            }
            if let Some(p) = e.placeholder.as_deref() {
                if !p.is_empty() && p != e.text {
                    line.push_str(&format!(" placeholder=\"{p}\""));
                }
            }
            if let Some(v) = e.value.as_deref() {
                if !v.is_empty() && v != e.text {
                    let prefix: String = v.chars().take(60).collect();
                    line.push_str(&format!(" value=\"{prefix}\""));
                }
            }
            if let Some(h) = e.href.as_deref() {
                if !h.is_empty() {
                    line.push_str(&format!(" → {h}"));
                }
            }
            if e.checked == Some(true) {
                line.push_str(" (已选中)");
            }
            if e.disabled == Some(true) {
                line.push_str(" (禁用)");
            }
            let has_label = !e.text.is_empty()
                || e.placeholder.as_deref().is_some_and(|p| !p.is_empty())
                || e.value.as_deref().is_some_and(|v| !v.is_empty())
                || e.href.as_deref().is_some_and(|h| !h.is_empty());
            if !has_label {
                if let (Some(x), Some(y)) = (e.x, e.y) {
                    line.push_str(&format!(" @({},{})", x.round() as i64, y.round() as i64));
                }
            }
            if e.in_view == Some(false) {
                line.push_str(" ↓");
            }
            let line_chars = line.chars().count();
            if body_chars + line_chars + 1 > elem_budget {
                omitted += 1;
                continue;
            }
            body.push('\n');
            body.push_str(&line);
            body_chars += line_chars + 1;
        }
        if omitted > 0 {
            let note = format!("\n…另有 {omitted} 个元素未列出（可滚动后重新 snapshot）");
            body_chars += note.chars().count();
            body.push_str(&note);
        }
        let excerpt = self.text.trim();
        let room = max_chars.saturating_sub(body_chars + 20);
        if !excerpt.is_empty() && room > 200 {
            let sliced: String = excerpt.chars().take(room).collect();
            body.push_str("\n页面文字摘录：\n");
            body.push_str(&sliced);
        }
        body
    }
}

pub const SNAPSHOT_SCRIPT: &str = r#"(() => {
  const MAX = 160;
  document.querySelectorAll('[data-hs-ref]').forEach(e => e.removeAttribute('data-hs-ref'));
  const sel = 'a[href],button,input:not([type=hidden]),textarea,select,summary,[role=button],[role=link],[role=tab],[role=menuitem],[role=checkbox],[role=radio],[role=option],[role=combobox],[role=searchbox],[role=textbox],[role=switch],[contenteditable=""],[contenteditable=true],[onclick]';
  const vw = innerWidth, vh = innerHeight;
  const clean = s => (s || '').replace(/\s+/g, ' ').trim();
  const label = el => {
    let t = el.getAttribute('aria-label') || '';
    if (!t && el.tagName !== 'INPUT' && el.tagName !== 'TEXTAREA' && el.tagName !== 'SELECT') t = el.innerText || '';
    if (!t && el.tagName === 'INPUT' && /^(submit|button|reset)$/i.test(el.type)) t = el.value || '';
    if (!t) t = el.getAttribute('title') || el.getAttribute('alt') || '';
    if (!t && el.querySelector) {
      const img = el.querySelector('img[alt]');
      if (img && img.alt) t = img.alt;
      if (!t) {
        const labelled = el.querySelector('[aria-label],[title]');
        if (labelled) t = labelled.getAttribute('aria-label') || labelled.getAttribute('title') || '';
      }
      if (!t) {
        const svgTitle = el.querySelector('svg title');
        if (svgTitle) t = svgTitle.textContent || '';
      }
    }
    if (!t && el.labels && el.labels.length) t = el.labels[0].innerText;
    return clean(t).slice(0, 80);
  };
  const visible = (el, s) => s.visibility !== 'hidden' && s.display !== 'none' && Number(s.opacity) > 0 && s.pointerEvents !== 'none';
  const inViewList = [], outList = [];
  const seen = new Set();
  for (const el of document.querySelectorAll(sel)) {
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) continue;
    const s = getComputedStyle(el);
    if (!visible(el, s)) continue;
    const inView = r.bottom > 0 && r.top < vh && r.right > 0 && r.left < vw;
    seen.add(el);
    (inView ? inViewList : outList).push([el, inView, r, false]);
  }
  const hasSeenAncestor = el => {
    let p = el.parentElement;
    while (p) { if (seen.has(p)) return true; p = p.parentElement; }
    return false;
  };
  const containsSeen = el => {
    for (const sEl of seen) { if (sEl !== el && el.contains(sEl)) return true; }
    return false;
  };
  const pointerCandidates = [];
  for (const el of document.querySelectorAll('div,span,li,p,label,i,img,svg,a:not([href])')) {
    if (seen.has(el)) continue;
    const r = el.getBoundingClientRect();
    if (r.width < 12 || r.height < 12 || r.width > vw * 0.7 || r.height > vh * 0.4 || r.width * r.height > vw * vh * 0.25) continue;
    if (!(r.bottom > 0 && r.top < vh && r.right > 0 && r.left < vw)) continue;
    const s = getComputedStyle(el);
    if (!visible(el, s) || s.cursor !== 'pointer') continue;
    if (hasSeenAncestor(el) || containsSeen(el)) continue;
    const cx = r.left + r.width / 2, cy = r.top + r.height / 2;
    const hit = document.elementFromPoint(cx, cy);
    if (!hit || !(hit === el || el.contains(hit) || hit.contains(el))) continue;
    pointerCandidates.push([el, r, label(el)]);
  }
  const pointerSet = new Set(pointerCandidates.map(c => c[0]));
  for (const [el, r, txt] of pointerCandidates) {
    let skip = false;
    let p = el.parentElement;
    while (p) {
      if (pointerSet.has(p)) {
        const pr = p.getBoundingClientRect();
        const pTxt = label(p);
        if ((txt && pTxt === txt) || (pr.width <= r.width * 2.2 && pr.height <= r.height * 2.2)) {
          skip = true;
          break;
        }
      }
      p = p.parentElement;
    }
    if (skip) continue;
    let hasTighterChild = false;
    for (const [child, cr, cTxt] of pointerCandidates) {
      if (child !== el && el.contains(child)) {
        if (!txt && !cTxt && cr.width >= r.width * 0.5 && cr.height >= r.height * 0.5) {
          hasTighterChild = false;
        } else if (cTxt && cTxt !== txt && cr.width * cr.height < r.width * r.height * 0.6) {
          hasTighterChild = true;
          break;
        }
      }
    }
    if (hasTighterChild) continue;
    inViewList.push([el, true, r, true]);
  }
  const picked = inViewList.concat(outList).slice(0, MAX);
  const elements = [];
  let n = 0;
  for (const [el, inView, r, isCustomClickable] of picked) {
    n += 1;
    el.setAttribute('data-hs-ref', String(n));
    const tag = el.tagName.toLowerCase();
    const type = (el.getAttribute('type') || '').toLowerCase() || null;
    const item = { ref: n, tag, text: label(el), inView };
    const role = el.getAttribute('role') || (isCustomClickable ? 'button' : null);
    if (role) item.role = role;
    if (type) item.type = type;
    if (inView) {
      item.x = Math.round(r.left + r.width / 2);
      item.y = Math.round(r.top + r.height / 2);
    }
    if (tag === 'a') { const h = el.getAttribute('href') || ''; item.href = h.length > 90 ? h.slice(0, 90) + '…' : h; }
    if ((tag === 'input' || tag === 'textarea' || tag === 'select') && type !== 'password') { const v = clean(el.value); if (v) item.value = v.slice(0, 80); }
    const ph = el.getAttribute('placeholder'); if (ph) item.placeholder = clean(ph).slice(0, 60);
    if (el.checked) item.checked = true;
    if (el.disabled || el.getAttribute('aria-disabled') === 'true') item.disabled = true;
    const name = el.getAttribute('name'); if (name) item.name = name.slice(0, 40);
    const ac = el.getAttribute('autocomplete'); if (ac) item.autocomplete = ac.slice(0, 40);
    elements.push(item);
  }
  const text = clean((document.body && document.body.innerText || '').replace(/\n{2,}/g, '\n')).slice(0, 4000);
  return JSON.stringify({ url: location.href, title: document.title, scrollY: scrollY,
    scrollHeight: document.documentElement.scrollHeight, viewportHeight: vh, elements, text });
})()"#;

pub fn locate_point_script(x: f64, y: f64) -> String {
    format!(
        r#"(() => {{
  const hit = document.elementFromPoint({x}, {y});
  if (!hit) return 'null';
  const clean = s => (s || '').replace(/\s+/g, ' ').trim();
  const extract = el => {{
    if (!el || el.nodeType !== 1) return '';
    let t = el.getAttribute('aria-label') || '';
    if (!t && el.tagName !== 'INPUT' && el.tagName !== 'TEXTAREA' && el.tagName !== 'SELECT') t = el.innerText || '';
    if (!t && el.tagName === 'INPUT') t = el.value || '';
    if (!t) t = el.getAttribute('title') || el.getAttribute('alt') || '';
    if (!t && el.querySelector) {{
      const img = el.querySelector('img[alt]');
      if (img && img.alt) t = img.alt;
    }}
    return clean(t).slice(0, 80);
  }};
  let text = extract(hit);
  let cur = hit.parentElement;
  for (let depth = 0; depth < 4 && cur && cur !== document.body && cur !== document.documentElement; depth++) {{
    const t = extract(cur);
    if (!text && t) {{
      text = t;
    }}
    const tag = cur.tagName.toLowerCase();
    const role = cur.getAttribute('role') || '';
    if (tag === 'button' || tag === 'a' || role === 'button' || role === 'link') {{
      if (t) text = t;
      break;
    }}
    cur = cur.parentElement;
  }}
  return JSON.stringify({{
    x: {x},
    y: {y},
    text,
    tag: hit.tagName.toLowerCase(),
    type: (hit.getAttribute('type') || '').toLowerCase(),
    name: hit.getAttribute('name') || '',
    autocomplete: hit.getAttribute('autocomplete') || '',
    placeholder: hit.getAttribute('placeholder') || '',
    reachable: true
  }});
}})()"#
    )
}

pub fn locate_script(ref_id: i64) -> String {
    format!(
        r#"(() => {{
  const el = document.querySelector('[data-hs-ref="{ref_id}"]');
  if (!el) return 'null';
  el.scrollIntoView({{ block: 'center', inline: 'center' }});
  const r = el.getBoundingClientRect();
  const t = (el.getAttribute('aria-label') || el.innerText || el.value || el.getAttribute('title') || '').replace(/\s+/g, ' ').trim().slice(0, 80);
  const x = r.left + r.width / 2, y = r.top + r.height / 2;
  const hit = document.elementFromPoint(x, y);
  return JSON.stringify({{ x, y, text: t, tag: el.tagName.toLowerCase(), type: (el.getAttribute('type') || '').toLowerCase(),
    name: el.getAttribute('name') || '', autocomplete: el.getAttribute('autocomplete') || '',
    placeholder: el.getAttribute('placeholder') || '',
    reachable: !!hit && (hit === el || el.contains(hit) || hit.contains(el)) }});
}})()"#
    )
}

pub fn focus_script(ref_id: i64) -> String {
    format!(
        r#"(() => {{
  const el = document.querySelector('[data-hs-ref="{ref_id}"]');
  if (!el) return false;
  el.focus();
  if (typeof el.select === 'function') {{ try {{ el.select(); }} catch (e) {{}} }}
  else if (el.isContentEditable) {{ document.execCommand('selectAll', false, null); }}
  return true;
}})()"#
    )
}

pub const SAME_TAB_SCRIPT: &str = r#"(() => {
  document.addEventListener('click', e => {
    const a = e.target && e.target.closest ? e.target.closest('a[target]') : null;
    if (a && a.target && a.target !== '_self') a.target = '_self';
  }, true);
  const nativeOpen = window.open;
  const makeStub = () => ({
    closed: false,
    close() { this.closed = true; },
    focus() {},
    blur() {},
    postMessage() {},
    location: window.location,
  });
  window.open = function (url) {
    if (url) {
      location.href = url;
      return makeStub();
    }
    return nativeOpen.apply(window, arguments);
  };
  try { window.close = function () {}; } catch (e) {}
})();"#;

pub const STEALTH_SCRIPT: &str = r#"(() => {
  try { if (navigator.webdriver) Object.defineProperty(Navigator.prototype, 'webdriver', { get: () => false }); } catch (e) {}
  try {
    const q = navigator.permissions && navigator.permissions.query.bind(navigator.permissions);
    if (q) navigator.permissions.query = p => (p && p.name === 'notifications') ? Promise.resolve({ state: Notification.permission === 'denied' ? 'prompt' : Notification.permission, onchange: null }) : q(p);
  } catch (e) {}
  try { if (!window.chrome) window.chrome = { runtime: {} }; } catch (e) {}
  try {
    if (screen.width <= 800) {
      const dims = { width: 1440, height: 900, availWidth: 1440, availHeight: 875, availLeft: 0, availTop: 25 };
      for (const k in dims) Object.defineProperty(Screen.prototype, k, { get: () => dims[k], configurable: true });
    }
  } catch (e) {}
})();"#;

pub const ACCEPT_LANGUAGE: &str = "zh-CN,zh,en";

pub fn ua_metadata(product: &str) -> Option<Value> {
    let full = product.rsplit('/').next()?;
    let major: i64 = full.split('.').next()?.parse().ok()?;
    let arch = if cfg!(target_arch = "aarch64") {
        "arm"
    } else {
        "x86"
    };
    let (platform, platform_version) = if cfg!(target_os = "macos") {
        ("macOS", "15.0.0")
    } else if cfg!(target_os = "windows") {
        ("Windows", "10.0.0")
    } else {
        ("Linux", "6.0.0")
    };
    Some(json!({
        "brands": [
            { "brand": "Not.A/Brand", "version": "8" },
            { "brand": "Chromium", "version": major.to_string() },
            { "brand": "Google Chrome", "version": major.to_string() }
        ],
        "fullVersionList": [
            { "brand": "Not.A/Brand", "version": "8.0.0.0" },
            { "brand": "Chromium", "version": full },
            { "brand": "Google Chrome", "version": full }
        ],
        "fullVersion": full,
        "platform": platform,
        "platformVersion": platform_version,
        "architecture": arch,
        "model": "",
        "mobile": false,
        "bitness": "64",
        "wow64": false
    }))
}

pub fn ua_platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "MacIntel"
    } else if cfg!(target_os = "windows") {
        "Win32"
    } else {
        "Linux x86_64"
    }
}

// MARK: - Safety

pub struct BrowserSafety;

impl BrowserSafety {
    /// Login / captcha walls: the model must hand off instead of filling them.
    pub fn looks_like_login_page(url: &str, title: &str) -> bool {
        if let Ok(parsed) = reqwest::Url::parse(url) {
            let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
            if host.starts_with("passport.")
                || host.starts_with("login.")
                || host.starts_with("signin.")
                || host.starts_with("accounts.")
                || host.starts_with("auth.")
                || host.starts_with("sso.")
                || host.starts_with("oauth.")
                || host.starts_with("sec.")
                || host.starts_with("verify.")
                || host.starts_with("captcha.")
            {
                return true;
            }
            let path = parsed.path().to_ascii_lowercase();
            if path.split('/').any(|seg| {
                matches!(
                    seg,
                    "login"
                        | "login.html"
                        | "login.aspx"
                        | "signin"
                        | "sign-in"
                        | "passport"
                        | "captcha"
                        | "oauth"
                        | "authorize"
                        | "sso"
                        | "user-login"
                        | "account-login"
                        | "verify"
                        | "verification"
                        | "punish"
                        | "baxia"
                        | "geetest"
                        | "waf"
                )
            }) {
                return true;
            }
            let path_and_query = format!(
                "{path}?{}",
                parsed.query().unwrap_or_default().to_ascii_lowercase()
            );
            if path_and_query.contains("punish")
                || path_and_query.contains("baxia")
                || path_and_query.contains("_____tmd_____")
                || path_and_query.contains("geetest")
                || path_and_query.contains("captcha")
                || path_and_query.contains("slider")
            {
                return true;
            }
        }
        let t = title.trim();
        let head = t
            .split(|c| matches!(c, '-' | '–' | '—' | '_' | '|' | '·' | '/'))
            .next()
            .map(str::trim)
            .unwrap_or(t);
        let tail = t
            .rsplit(|c| matches!(c, '-' | '–' | '—' | '_' | '|' | '·' | '/'))
            .next()
            .map(str::trim)
            .unwrap_or(t);
        let wall_names = [
            "欢迎登录",
            "登录",
            "账号登录",
            "扫码登录",
            "手机登录",
            "手机号登录",
            "验证码登录",
            "微信登录",
            "安全验证",
            "请登录",
            "验证码",
            "滑块",
            "滑块验证",
            "拖动滑块",
            "滑动验证",
            "人机验证",
            "访问验证",
            "反爬虫",
            "robot check",
            "verification",
            "verify",
            "captcha",
            "sign in",
            "log in",
            "login",
        ];
        [t, head, tail].iter().any(|candidate| {
            let lower = candidate.to_lowercase();
            wall_names
                .iter()
                .any(|w| lower == *w || lower.starts_with(&format!("{w} ")))
        })
    }

    /// Lightweight JS snippet evaluated during `sync_title_and_url` to capture
    /// title, URL, and visible DOM login/QR/slider-captcha walls in a single CDP roundtrip.
    pub const SYNC_META_SCRIPT: &'static str = r#"(() => {
        const isVisible = (el) => {
            if (!el) return false;
            const s = getComputedStyle(el);
            if (s.display === 'none' || s.visibility === 'hidden' || parseFloat(s.opacity) === 0) return false;
            const r = el.getBoundingClientRect();
            return r.width > 1 && r.height > 1;
        };
        let loginWall = false;
        const pwInputs = document.querySelectorAll('input[type="password"]');
        for (const el of pwInputs) {
            if (isVisible(el)) { loginWall = true; break; }
        }
        if (!loginWall) {
            const captchaEls = document.querySelectorAll('#nc_1_n1z, .nc-container, .nc_scale, .baxia-dialog, [id*="baxia"], [class*="baxia" i], [class*="captcha" i], [id*="captcha" i], [class*="geetest" i], iframe[src*="punish"], iframe[src*="baxia"], iframe[src*="captcha"], iframe[src*="verify"]');
            for (const el of captchaEls) {
                if (isVisible(el)) { loginWall = true; break; }
            }
        }
        if (!loginWall) {
            const dialogs = document.querySelectorAll('[role="dialog"], [aria-modal="true"], [class*="login" i], [id*="login" i], [class*="passport" i], [class*="signin" i]');
            const re = /扫码登录|验证码登录|手机号登录|手机登录|账号登录|微信登录|立即登录|请登录|安全验证|向右滑动|拖动滑块|滑块验证|滑动完成验证|请按住滑块|人机验证|访问验证|sign\s*in|log\s*in/i;
            for (const d of dialogs) {
                if (!isVisible(d)) continue;
                const txt = (d.innerText || '').trim();
                if (txt.length > 0 && txt.length < 1500 && re.test(txt)) {
                    const r = d.getBoundingClientRect();
                    if (r.width >= 200 && r.height >= 140) {
                        loginWall = true;
                        break;
                    }
                }
            }
        }
        return JSON.stringify({ title: document.title || '', url: location.href || '', loginWall });
    })()"#;

    /// Final purchase / payment steps: always require explicit user confirmation.
    pub fn is_payment_action(label: &str) -> bool {
        let t = label
            .to_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if t.is_empty() {
            return false;
        }
        const PAYMENT_PHRASES: &[&str] = &[
            "提交订单",
            "立即支付",
            "确认支付",
            "去支付",
            "确认付款",
            "立即付款",
            "确认下单",
            "提交并支付",
            "确认购买",
            "支付订单",
            "马上支付",
            "确认并支付",
            "place order",
            "pay now",
            "complete purchase",
            "confirm payment",
            "submit order",
            "confirm order",
            "complete order",
            "confirm and pay",
            "proceed to pay",
        ];
        if PAYMENT_PHRASES.iter().any(|p| t.contains(p)) {
            return true;
        }
        let compact = t.replace(' ', "");
        const SHORT_PAYMENT_WORDS: &[&str] = &["支付", "付款", "下单", "pay", "buy", "购买"];
        compact.chars().count() <= 6 && SHORT_PAYMENT_WORDS.iter().any(|w| compact.contains(w))
    }

    /// Password, payment-card and verification-code fields are never filled by the model.
    pub fn is_sensitive_field(
        input_type: Option<&str>,
        name: Option<&str>,
        autocomplete: Option<&str>,
        label: Option<&str>,
    ) -> bool {
        if input_type
            .map(|s| s.eq_ignore_ascii_case("password"))
            .unwrap_or(false)
        {
            return true;
        }
        let haystack = [name, autocomplete, label]
            .into_iter()
            .flatten()
            .map(|s| s.to_lowercase())
            .collect::<Vec<_>>()
            .join(" ");
        const WORDS: &[&str] = &[
            "password",
            "passwd",
            "cc-number",
            "cc-csc",
            "cc-exp",
            "cardnumber",
            "card-number",
            "cvv",
            "cvc",
            "security code",
            "one-time-code",
            "captcha",
            "sms_code",
            "verify_code",
            "verification code",
            "密码",
            "卡号",
            "安全码",
            "验证码",
        ];
        WORDS.iter().any(|w| haystack.contains(w))
    }
}

// MARK: - Keys and URLs

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrowserKey {
    pub key: &'static str,
    pub code: &'static str,
    pub key_code: i64,
    pub text: Option<&'static str>,
}

pub fn named_key(name: &str) -> Option<BrowserKey> {
    let norm: String = name
        .to_ascii_lowercase()
        .chars()
        .filter(|c| !matches!(c, ' ' | '_'))
        .collect();
    let canonical = match norm.as_str() {
        "return" => "enter",
        "esc" => "escape",
        "up" => "arrowup",
        "down" => "arrowdown",
        "left" => "arrowleft",
        "right" => "arrowright",
        other => other,
    };
    Some(match canonical {
        "enter" => BrowserKey {
            key: "Enter",
            code: "Enter",
            key_code: 13,
            text: Some("\r"),
        },
        "tab" => BrowserKey {
            key: "Tab",
            code: "Tab",
            key_code: 9,
            text: None,
        },
        "escape" => BrowserKey {
            key: "Escape",
            code: "Escape",
            key_code: 27,
            text: None,
        },
        "backspace" => BrowserKey {
            key: "Backspace",
            code: "Backspace",
            key_code: 8,
            text: None,
        },
        "delete" => BrowserKey {
            key: "Delete",
            code: "Delete",
            key_code: 46,
            text: None,
        },
        "arrowup" => BrowserKey {
            key: "ArrowUp",
            code: "ArrowUp",
            key_code: 38,
            text: None,
        },
        "arrowdown" => BrowserKey {
            key: "ArrowDown",
            code: "ArrowDown",
            key_code: 40,
            text: None,
        },
        "arrowleft" => BrowserKey {
            key: "ArrowLeft",
            code: "ArrowLeft",
            key_code: 37,
            text: None,
        },
        "arrowright" => BrowserKey {
            key: "ArrowRight",
            code: "ArrowRight",
            key_code: 39,
            text: None,
        },
        "pageup" => BrowserKey {
            key: "PageUp",
            code: "PageUp",
            key_code: 33,
            text: None,
        },
        "pagedown" => BrowserKey {
            key: "PageDown",
            code: "PageDown",
            key_code: 34,
            text: None,
        },
        "home" => BrowserKey {
            key: "Home",
            code: "Home",
            key_code: 36,
            text: None,
        },
        "end" => BrowserKey {
            key: "End",
            code: "End",
            key_code: 35,
            text: None,
        },
        "space" => BrowserKey {
            key: " ",
            code: "Space",
            key_code: 32,
            text: Some(" "),
        },
        _ => return None,
    })
}

pub fn key_events(k: BrowserKey, modifiers: i32) -> [Value; 2] {
    let mut down = json!({
        "type": if k.text.is_none() { "rawKeyDown" } else { "keyDown" },
        "key": k.key,
        "code": k.code,
        "windowsVirtualKeyCode": k.key_code,
        "modifiers": modifiers,
    });
    if let (Some(text), 0) = (k.text, modifiers) {
        if let Some(obj) = down.as_object_mut() {
            obj.insert("text".to_string(), json!(text));
            obj.insert("unmodifiedText".to_string(), json!(text));
        }
    }
    let up = json!({
        "type": "keyUp",
        "key": k.key,
        "code": k.code,
        "windowsVirtualKeyCode": k.key_code,
        "modifiers": modifiers,
    });
    [down, up]
}

fn strip_ipv6_brackets(host: &str) -> &str {
    host.strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host)
}

fn is_blocked_metadata_ipv4(ip: std::net::Ipv4Addr) -> bool {
    let o = ip.octets();
    // Link-local 169.254.0.0/16 (AWS/GCP/Azure IMDS 169.254.169.254, ECS 169.254.170.2)
    // and Alibaba Cloud metadata 100.100.100.200.
    (o[0] == 169 && o[1] == 254) || o == [100, 100, 100, 200]
}

fn is_blocked_metadata_host(host: &str) -> bool {
    let normalized = strip_ipv6_brackets(host)
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if matches!(
        normalized.as_str(),
        "metadata.google.internal"
            | "metadata.goog"
            | "metadata.azure.internal"
            | "metadata.tencentyun.com"
            | "metadata.aliyun.internal"
            | "instance-data"
            | "metadata"
    ) {
        return true;
    }
    if let Ok(ip) = normalized.parse::<std::net::IpAddr>() {
        return match ip {
            std::net::IpAddr::V4(v4) => is_blocked_metadata_ipv4(v4),
            std::net::IpAddr::V6(v6) => {
                if let Some(v4) = v6.to_ipv4_mapped() {
                    return is_blocked_metadata_ipv4(v4);
                }
                let segs = v6.segments();
                // AWS IPv6 IMDS fd00:ec2::254 or link-local fe80::/10
                v6 == std::net::Ipv6Addr::new(0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254)
                    || (segs[0] & 0xffc0) == 0xfe80
            }
        };
    }
    false
}

/// Returns true if the URL's host is loopback, link-local, or private/internal network.
pub fn is_private_or_loopback_host(url_str: &str) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url_str) else {
        return false;
    };
    let Some(raw_host) = parsed.host_str() else {
        return false;
    };
    let host = strip_ipv6_brackets(raw_host)
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
    {
        return true;
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return match ip {
            std::net::IpAddr::V4(v4) => {
                let o = v4.octets();
                v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    || (o[0] == 100 && (o[1] & 0b1100_0000) == 64) // 100.64.0.0/10 CGNAT
            }
            std::net::IpAddr::V6(v6) => {
                if let Some(v4) = v6.to_ipv4_mapped() {
                    let o = v4.octets();
                    return v4.is_loopback()
                        || v4.is_private()
                        || v4.is_link_local()
                        || v4.is_unspecified()
                        || (o[0] == 100 && (o[1] & 0b1100_0000) == 64);
                }
                let segs = v6.segments();
                v6.is_loopback()
                    || v6.is_unspecified()
                    || (segs[0] & 0xfe00) == 0xfc00 // fc00::/7 ULA
                    || (segs[0] & 0xffc0) == 0xfe80 // fe80::/10 link-local
            }
        };
    }
    false
}

/// Validates and normalizes a browser navigation target.
/// Only `http://` and `https://` URLs are allowed; `file://`, `chrome://`, `data:`,
/// `javascript:`, and cloud metadata / link-local hosts are rejected.
pub fn validate_browser_url(raw: &str) -> Result<String, String> {
    let s = raw.trim();
    if s.is_empty() {
        return Err("浏览器导航 URL 不能为空".to_string());
    }
    if let Ok(parsed) = reqwest::Url::parse(s) {
        let scheme = parsed.scheme().to_ascii_lowercase();
        if matches!(scheme.as_str(), "http" | "https") {
            let Some(host) = parsed.host_str() else {
                return Err("浏览器导航 URL 缺少主机名".to_string());
            };
            if is_blocked_metadata_host(host) {
                return Err(format!(
                    "禁止浏览器访问云元数据或链路本地地址: {host}"
                ));
            }
            return Ok(parsed.to_string());
        }
        if s.contains("://")
            || matches!(
                scheme.as_str(),
                "file"
                    | "chrome"
                    | "chrome-extension"
                    | "devtools"
                    | "data"
                    | "javascript"
                    | "view-source"
                    | "about"
                    | "blob"
                    | "ftp"
                    | "ws"
                    | "wss"
            )
        {
            return Err(format!(
                "禁止浏览器访问不安全的协议: {scheme}"
            ));
        }
    }
    if !s.contains(char::is_whitespace) && s.contains('.') {
        if let Ok(parsed) = reqwest::Url::parse(&format!("https://{s}")) {
            if let Some(host) = parsed.host_str() {
                if is_blocked_metadata_host(host) {
                    return Err(format!(
                        "禁止浏览器访问云元数据或链路本地地址: {host}"
                    ));
                }
                return Ok(parsed.to_string());
            }
        }
    }
    let mut search = reqwest::Url::parse("https://www.bing.com/search")
        .map_err(|e| format!("构造搜索 URL 失败: {e}"))?;
    search.query_pairs_mut().append_pair("q", s);
    Ok(search.to_string())
}

/// Returns true if a runtime page URL (after redirects or popups) is permitted.
pub fn is_allowed_runtime_navigation_url(url: &str) -> bool {
    let trimmed = url.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("about:blank") {
        return true;
    }
    let Ok(parsed) = reqwest::Url::parse(trimmed) else {
        return false;
    };
    let scheme = parsed.scheme().to_ascii_lowercase();
    if !matches!(scheme.as_str(), "http" | "https") {
        return false;
    }
    parsed
        .host_str()
        .is_some_and(|h| !is_blocked_metadata_host(h))
}

/// "jd.com" -> https://jd.com, "http://x" kept, plain words -> Bing search.
/// Rejects disallowed schemes (`file://`, `chrome://`, `data:`, etc.) and cloud metadata hosts.
pub fn normalize_browser_url(raw: &str) -> Option<String> {
    validate_browser_url(raw).ok()
}

/// Checks whether a resolved target IP is safe for the browser forward proxy.
/// Rejects loopback (`127.0.0.0/8`, `::1`, `0.0.0.0/8`) so web scripts cannot probe
/// Worker-local ports (such as Chromium's random CDP port), as well as cloud metadata,
/// link-local, unspecified, broadcast, and multicast addresses.
pub fn is_allowed_browser_proxy_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            let o = v4.octets();
            !(v4.is_loopback()
                || v4.is_unspecified()
                || v4.is_multicast()
                || v4.is_broadcast()
                || o[0] == 0
                || is_blocked_metadata_ipv4(v4))
        }
        std::net::IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_allowed_browser_proxy_ip(std::net::IpAddr::V4(v4));
            }
            let segs = v6.segments();
            let is_aws_imds = v6 == std::net::Ipv6Addr::new(0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254);
            let is_link_local = (segs[0] & 0xffc0) == 0xfe80;
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || is_aws_imds
                || is_link_local)
        }
    }
}

/// Validates and normalizes a `host:port` target requested over the browser forward proxy
/// before DNS lookup. Post-DNS resolved addresses must also pass `is_allowed_browser_proxy_ip`.
pub fn validate_browser_proxy_host(raw_host: &str, port: u16) -> Result<String, String> {
    if port == 0 {
        return Err("代理目标端口不能为 0".to_string());
    }
    let trimmed = strip_ipv6_brackets(raw_host.trim()).trim_end_matches('.');
    if trimmed.is_empty()
        || trimmed.len() > 253
        || trimmed
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '/' | '\\' | '@' | '?'))
    {
        return Err("无效的代理目标主机名".to_string());
    }
    let normalized = trimmed.to_ascii_lowercase();
    if normalized == "localhost"
        || normalized.ends_with(".localhost")
        || is_blocked_metadata_host(&normalized)
    {
        return Err(format!("禁止代理访问本机回环或云元数据地址: {normalized}"));
    }
    if let Ok(ip) = normalized.parse::<std::net::IpAddr>() {
        if !is_allowed_browser_proxy_ip(ip) {
            return Err(format!("禁止代理访问受限 IP 地址: {ip}"));
        }
        return Ok(ip.to_string());
    }
    Ok(normalized)
}
