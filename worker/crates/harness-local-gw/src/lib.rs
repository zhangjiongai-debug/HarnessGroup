pub mod db;

use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use dashmap::DashMap;
use futures_util::StreamExt;
use harness_engine::{execute_stateless_run, InterruptBridge};
use harness_llm::LlmClient;
use harness_proto::harness::v1::{
    run_event, workspace_source, CancelRunRequest, CancelRunResponse, CreateSessionRequest,
    CreateSessionResponse, DeleteMcpServerRequest, DeleteMcpServerResponse, DeleteMemoryRequest,
    DeleteMemoryResponse, DeleteModelProfileRequest, DeleteModelProfileResponse,
    DeleteProjectRequest, DeleteProjectResponse, DeleteSessionRequest, DeleteSessionResponse,
    DeleteSkillRequest, DeleteSkillResponse, EndpointMode, ExecutionPolicy, GetRunRequest,
    GetRunResponse, GetSessionRequest, GetSessionResponse, GetSystemInfoRequest,
    GetSystemInfoResponse, GitWorkspace, ListMcpServersRequest, ListMcpServersResponse,
    ListMemoriesRequest, ListMemoriesResponse, ListModelProfilesRequest,
    ListModelProfilesResponse, ListProjectsRequest, ListProjectsResponse, ListRunsRequest,
    ListRunsResponse, ListSessionsRequest, ListSessionsResponse, ListSkillsRequest,
    ListSkillsResponse, ModelRouting, PermissionMode, ResolveInterruptRequest,
    ResolveInterruptResponse, RunEvent, RunRecord, RunStatus, SandboxPolicy, SubmitTurnRequest,
    SubmitTurnResponse, SubscribeRunEventsRequest, TaskDispatchBundle, UpdateSessionRequest,
    UpdateSessionResponse, UpsertMcpServerRequest, UpsertMcpServerResponse, UpsertMemoryRequest,
    UpsertMemoryResponse, UpsertModelProfileRequest, UpsertModelProfileResponse,
    UpsertProjectRequest, UpsertProjectResponse, UpsertSkillRequest, UpsertSkillResponse,
    WorkspaceSource,
};
use harness_proto::{API_VERSION, MIN_COMPATIBLE_VERSION};
use prost::Message;
use rand::RngCore;
use serde::{de::DeserializeOwned, Serialize};
use serde_json::json;
use tokio::sync::broadcast;
use tokio_stream::wrappers::BroadcastStream;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::db::{now_ms, LocalStore};

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct LocalEndpointMetadata {
    pub pid: u32,
    pub socket_path: String,
    pub http_url: String,
    pub token: String,
    pub api_version: String,
}

pub struct LocalDaemonConfig {
    pub data_dir: PathBuf,
    pub socket_path: PathBuf,
    pub tcp_listen: SocketAddr,
    pub default_workspace_dir: PathBuf,
}

struct DaemonState {
    instance_id: String,
    store: Arc<LocalStore>,
    llm: LlmClient,
    interrupts: InterruptBridge,
    active_cancels: DashMap<String, CancellationToken>,
    event_channels: DashMap<String, broadcast::Sender<RunEvent>>,
}

#[derive(Clone)]
struct AuthConfig {
    token: String,
    require_token: bool,
}

pub async fn serve_local_daemon(
    cfg: LocalDaemonConfig,
    shutdown: CancellationToken,
) -> Result<(), String> {
    std::fs::create_dir_all(&cfg.data_dir).map_err(|e| e.to_string())?;
    if let Some(sock_dir) = cfg.socket_path.parent() {
        std::fs::create_dir_all(sock_dir).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(sock_dir, std::fs::Permissions::from_mode(0o700));
        }
    }

    let db_path = cfg.data_dir.join("local.db");
    let store = Arc::new(LocalStore::open(&db_path, cfg.default_workspace_dir)?);

    let mut secret_bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut secret_bytes);
    let ipc_token = hex::encode(secret_bytes);

    let state = Arc::new(DaemonState {
        instance_id: format!("local-{}", &Uuid::new_v4().simple().to_string()[..8]),
        store,
        llm: LlmClient::new(),
        interrupts: InterruptBridge::new(),
        active_cancels: DashMap::new(),
        event_channels: DashMap::new(),
    });

    // Bind TCP loopback listener with mandatory X-Harness-Local-Token & browser Origin rejection.
    let tcp_listener = tokio::net::TcpListener::bind(cfg.tcp_listen)
        .await
        .map_err(|e| format!("bind local tcp {}: {e}", cfg.tcp_listen))?;
    let bound_addr = tcp_listener.local_addr().map_err(|e| e.to_string())?;
    let http_url = format!("http://{bound_addr}");

    // Also bind 0600 Unix Domain Socket for direct UDS clients.
    let _ = std::fs::remove_file(&cfg.socket_path);
    #[cfg(unix)]
    let uds_listener = {
        let l = tokio::net::UnixListener::bind(&cfg.socket_path)
            .map_err(|e| format!("bind local socket {}: {e}", cfg.socket_path.display()))?;
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&cfg.socket_path, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| e.to_string())?;
        l
    };

    // Write 0600 local.json discovery file for native desktop clients running as current OS user.
    let meta = LocalEndpointMetadata {
        pid: std::process::id(),
        socket_path: cfg.socket_path.to_string_lossy().into_owned(),
        http_url: http_url.clone(),
        token: ipc_token.clone(),
        api_version: API_VERSION.to_string(),
    };
    let meta_path = cfg
        .socket_path
        .parent()
        .unwrap_or(&cfg.data_dir)
        .join("local.json");
    let meta_json = serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?;
    std::fs::write(&meta_path, meta_json).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&meta_path, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| e.to_string())?;
    }

    tracing::info!(
        "harnessd local listening on UDS={} and TCP={} (0600 token-protected)",
        cfg.socket_path.display(),
        http_url
    );

    let tcp_app = build_router(
        Arc::clone(&state),
        AuthConfig {
            token: ipc_token,
            require_token: true,
        },
    );

    #[cfg(unix)]
    let uds_app = build_router(
        Arc::clone(&state),
        AuthConfig {
            token: String::new(),
            require_token: false,
        },
    );

    let shut_tcp = shutdown.clone();
    let tcp_task = tokio::spawn(async move {
        let _ = axum::serve(tcp_listener, tcp_app)
            .with_graceful_shutdown(async move { shut_tcp.cancelled().await })
            .await;
    });

    #[cfg(unix)]
    let uds_task = {
        let shut_uds = shutdown.clone();
        tokio::spawn(async move {
            let _ = axum::serve(uds_listener, uds_app)
                .with_graceful_shutdown(async move { shut_uds.cancelled().await })
                .await;
        })
    };

    let _ = tcp_task.await;
    #[cfg(unix)]
    let _ = uds_task.await;

    let _ = std::fs::remove_file(&cfg.socket_path);
    let _ = std::fs::remove_file(&meta_path);
    Ok(())
}

fn build_router(state: Arc<DaemonState>, auth: AuthConfig) -> Router {
    Router::new()
        .route("/healthz", get(handle_healthz))
        // CatalogService
        .route("/harness.v1.CatalogService/GetSystemInfo", post(rpc_get_system_info))
        .route("/harness.v1.CatalogService/UpsertProject", post(rpc_upsert_project))
        .route("/harness.v1.CatalogService/ListProjects", post(rpc_list_projects))
        .route("/harness.v1.CatalogService/DeleteProject", post(rpc_delete_project))
        .route("/harness.v1.CatalogService/CreateSession", post(rpc_create_session))
        .route("/harness.v1.CatalogService/GetSession", post(rpc_get_session))
        .route("/harness.v1.CatalogService/ListSessions", post(rpc_list_sessions))
        .route("/harness.v1.CatalogService/UpdateSession", post(rpc_update_session))
        .route("/harness.v1.CatalogService/DeleteSession", post(rpc_delete_session))
        .route("/harness.v1.CatalogService/UpsertModelProfile", post(rpc_upsert_model_profile))
        .route("/harness.v1.CatalogService/ListModelProfiles", post(rpc_list_model_profiles))
        .route("/harness.v1.CatalogService/DeleteModelProfile", post(rpc_delete_model_profile))
        .route("/harness.v1.CatalogService/ListMemories", post(rpc_list_memories))
        .route("/harness.v1.CatalogService/UpsertMemory", post(rpc_upsert_memory))
        .route("/harness.v1.CatalogService/DeleteMemory", post(rpc_delete_memory))
        .route("/harness.v1.CatalogService/ListSkills", post(rpc_list_skills))
        .route("/harness.v1.CatalogService/UpsertSkill", post(rpc_upsert_skill))
        .route("/harness.v1.CatalogService/DeleteSkill", post(rpc_delete_skill))
        .route("/harness.v1.CatalogService/ListMcpServers", post(rpc_list_mcp_servers))
        .route("/harness.v1.CatalogService/UpsertMcpServer", post(rpc_upsert_mcp_server))
        .route("/harness.v1.CatalogService/DeleteMcpServer", post(rpc_delete_mcp_server))
        // ExecutionService
        .route("/harness.v1.ExecutionService/SubmitTurn", post(rpc_submit_turn))
        .route("/harness.v1.ExecutionService/SubscribeRunEvents", post(rpc_subscribe_run_events))
        .route("/harness.v1.ExecutionService/ResolveInterrupt", post(rpc_resolve_interrupt))
        .route("/harness.v1.ExecutionService/CancelRun", post(rpc_cancel_run))
        .route("/harness.v1.ExecutionService/GetRun", post(rpc_get_run))
        .route("/harness.v1.ExecutionService/ListRuns", post(rpc_list_runs))
        .layer(middleware::from_fn_with_state(auth, enforce_local_ipc_security))
        .with_state(state)
}

async fn enforce_local_ipc_security(
    State(auth): State<AuthConfig>,
    req: Request<Body>,
    next: Next,
) -> Response {
    let headers = req.headers();
    // Strictly block any browser cross-site invocation (CSRF / localhost SSRF).
    if headers.contains_key("origin")
        || headers.contains_key("sec-fetch-site")
        || headers.contains_key("sec-fetch-mode")
    {
        return (
            StatusCode::FORBIDDEN,
            "browser cross-origin requests are forbidden on local daemon",
        )
            .into_response();
    }
    if auth.require_token {
        let provided = headers
            .get("x-harness-local-token")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if provided != auth.token {
            return (
                StatusCode::UNAUTHORIZED,
                "missing or invalid X-Harness-Local-Token",
            )
                .into_response();
        }
    }
    next.run(req).await
}

async fn handle_healthz(State(st): State<Arc<DaemonState>>) -> impl IntoResponse {
    axum::Json(json!({
        "status": "ok",
        "mode": "local_daemon",
        "api_version": API_VERSION,
        "instance_id": st.instance_id,
    }))
}

fn decode_connect_unary<T: Message + Default + DeserializeOwned>(
    headers: &HeaderMap,
    body: &Bytes,
) -> Result<(T, bool), Response> {
    let ct = headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/json")
        .to_lowercase();
    let is_proto = ct.contains("proto");
    // Strip optional 5-byte Connect envelope if sent on streaming/connect+json
    let payload = if (ct.contains("connect+") || is_proto)
        && body.len() >= 5
        && (body[0] == 0 || body[0] == 2)
    {
        let frame_len =
            u32::from_be_bytes([body[1], body[2], body[3], body[4]]) as usize;
        if 5 + frame_len <= body.len() {
            &body[5..5 + frame_len]
        } else {
            &body[..]
        }
    } else {
        &body[..]
    };

    if is_proto {
        T::decode(payload)
            .map(|m| (m, true))
            .map_err(|e| connect_err(StatusCode::BAD_REQUEST, "invalid_argument", &e.to_string()))
    } else {
        let slice = if payload.is_empty() { b"{}" } else { payload };
        serde_json::from_slice::<T>(slice)
            .map(|m| (m, false))
            .map_err(|e| connect_err(StatusCode::BAD_REQUEST, "invalid_argument", &e.to_string()))
    }
}

fn encode_connect_unary<T: Message + Serialize>(msg: &T, as_proto: bool) -> Response {
    if as_proto {
        (
            StatusCode::OK,
            [(axum::http::header::CONTENT_TYPE, "application/proto")],
            msg.encode_to_vec(),
        )
            .into_response()
    } else {
        let body = serde_json::to_vec(msg).unwrap_or_else(|_| b"{}".to_vec());
        (
            StatusCode::OK,
            [(axum::http::header::CONTENT_TYPE, "application/json")],
            body,
        )
            .into_response()
    }
}

fn connect_err(status: StatusCode, code: &str, message: &str) -> Response {
    let body = serde_json::to_vec(&json!({
        "code": code,
        "message": message,
    }))
    .unwrap_or_default();
    (
        status,
        [(axum::http::header::CONTENT_TYPE, "application/json")],
        body,
    )
        .into_response()
}

fn encode_connect_stream_frame(flags: u8, payload: &[u8]) -> Bytes {
    let len = u32::try_from(payload.len()).unwrap_or(0);
    let mut out = Vec::with_capacity(5 + payload.len());
    out.push(flags);
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(payload);
    Bytes::from(out)
}

// --- CatalogService Handlers ---

async fn rpc_get_system_info(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let Ok((_, is_proto)) = decode_connect_unary::<GetSystemInfoRequest>(&headers, &body) else {
        return connect_err(StatusCode::BAD_REQUEST, "invalid_argument", "bad request");
    };
    let res = GetSystemInfoResponse {
        api_version: API_VERSION.to_string(),
        min_compatible_version: MIN_COMPATIBLE_VERSION.to_string(),
        mode: EndpointMode::LocalDaemon as i32,
        instance_id: st.instance_id.clone(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        default_workspace_path: st
            .store
            .default_workspace_dir
            .to_string_lossy()
            .into_owned(),
        online_workers: 1,
    };
    encode_connect_unary(&res, is_proto)
}

async fn rpc_upsert_project(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (req, is_proto) = match decode_connect_unary::<UpsertProjectRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let Some(p) = req.project else {
        return connect_err(StatusCode::BAD_REQUEST, "invalid_argument", "project required");
    };
    match st.store.upsert_project(p, req.git_secret) {
        Ok(saved) => encode_connect_unary(&UpsertProjectResponse { project: Some(saved) }, is_proto),
        Err(e) => connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e),
    }
}

async fn rpc_list_projects(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (_, is_proto) = match decode_connect_unary::<ListProjectsRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    match st.store.list_projects() {
        Ok(projects) => encode_connect_unary(&ListProjectsResponse { projects }, is_proto),
        Err(e) => connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e),
    }
}

async fn rpc_delete_project(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (req, is_proto) = match decode_connect_unary::<DeleteProjectRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    match st.store.delete_project(&req.project_id) {
        Ok(()) => encode_connect_unary(&DeleteProjectResponse { ok: true }, is_proto),
        Err(e) => connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e),
    }
}

async fn rpc_create_session(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (req, is_proto) = match decode_connect_unary::<CreateSessionRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    match st.store.create_session(&req.project_id, &req.title) {
        Ok(s) => encode_connect_unary(&CreateSessionResponse { session: Some(s) }, is_proto),
        Err(e) => connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e),
    }
}

async fn rpc_get_session(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (req, is_proto) = match decode_connect_unary::<GetSessionRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    match st.store.get_session(&req.session_id) {
        Ok(Some(s)) => encode_connect_unary(&GetSessionResponse { session: Some(s) }, is_proto),
        Ok(None) => connect_err(StatusCode::NOT_FOUND, "not_found", "session not found"),
        Err(e) => connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e),
    }
}

async fn rpc_list_sessions(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (req, is_proto) = match decode_connect_unary::<ListSessionsRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    match st.store.list_sessions(&req.project_id) {
        Ok(sessions) => encode_connect_unary(&ListSessionsResponse { sessions }, is_proto),
        Err(e) => connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e),
    }
}

async fn rpc_update_session(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (req, is_proto) = match decode_connect_unary::<UpdateSessionRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    match st.store.update_session_title(&req.session_id, &req.title) {
        Ok(Some(summary)) => {
            encode_connect_unary(&UpdateSessionResponse { summary: Some(summary) }, is_proto)
        }
        Ok(None) => connect_err(StatusCode::NOT_FOUND, "not_found", "session not found"),
        Err(e) => connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e),
    }
}

async fn rpc_delete_session(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (req, is_proto) = match decode_connect_unary::<DeleteSessionRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    match st.store.delete_session(&req.session_id) {
        Ok(()) => encode_connect_unary(&DeleteSessionResponse { ok: true }, is_proto),
        Err(e) => connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e),
    }
}

async fn rpc_upsert_model_profile(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (req, is_proto) = match decode_connect_unary::<UpsertModelProfileRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let Some(p) = req.profile else {
        return connect_err(StatusCode::BAD_REQUEST, "invalid_argument", "profile required");
    };
    match st.store.upsert_model_profile(p, req.api_key) {
        Ok(saved) => {
            encode_connect_unary(&UpsertModelProfileResponse { profile: Some(saved) }, is_proto)
        }
        Err(e) => connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e),
    }
}

async fn rpc_list_model_profiles(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (_, is_proto) = match decode_connect_unary::<ListModelProfilesRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    match st.store.list_model_profiles() {
        Ok(profiles) => encode_connect_unary(&ListModelProfilesResponse { profiles }, is_proto),
        Err(e) => connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e),
    }
}

async fn rpc_delete_model_profile(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (req, is_proto) = match decode_connect_unary::<DeleteModelProfileRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    match st.store.delete_model_profile(&req.profile_id) {
        Ok(()) => encode_connect_unary(&DeleteModelProfileResponse { ok: true }, is_proto),
        Err(e) => connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e),
    }
}

async fn rpc_list_memories(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (req, is_proto) = match decode_connect_unary::<ListMemoriesRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    match st.store.list_memories(&req.project_id) {
        Ok(memories) => encode_connect_unary(&ListMemoriesResponse { memories }, is_proto),
        Err(e) => connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e),
    }
}

async fn rpc_upsert_memory(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (req, is_proto) = match decode_connect_unary::<UpsertMemoryRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let Some(m) = req.memory else {
        return connect_err(StatusCode::BAD_REQUEST, "invalid_argument", "memory required");
    };
    match st.store.upsert_memory(&req.project_id, m) {
        Ok(saved) => encode_connect_unary(&UpsertMemoryResponse { memory: Some(saved) }, is_proto),
        Err(e) => connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e),
    }
}

async fn rpc_delete_memory(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (req, is_proto) = match decode_connect_unary::<DeleteMemoryRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    match st.store.delete_memory(&req.project_id, &req.slug) {
        Ok(()) => encode_connect_unary(&DeleteMemoryResponse { ok: true }, is_proto),
        Err(e) => connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e),
    }
}

async fn rpc_list_skills(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (req, is_proto) = match decode_connect_unary::<ListSkillsRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    match st.store.list_skills(&req.project_id) {
        Ok(skills) => encode_connect_unary(&ListSkillsResponse { skills }, is_proto),
        Err(e) => connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e),
    }
}

async fn rpc_upsert_skill(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (req, is_proto) = match decode_connect_unary::<UpsertSkillRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let Some(sk) = req.skill else {
        return connect_err(StatusCode::BAD_REQUEST, "invalid_argument", "skill required");
    };
    match st.store.upsert_skill(&req.project_id, sk) {
        Ok(saved) => encode_connect_unary(&UpsertSkillResponse { skill: Some(saved) }, is_proto),
        Err(e) => connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e),
    }
}

async fn rpc_delete_skill(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (req, is_proto) = match decode_connect_unary::<DeleteSkillRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    match st.store.delete_skill(&req.skill_id) {
        Ok(()) => encode_connect_unary(&DeleteSkillResponse { ok: true }, is_proto),
        Err(e) => connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e),
    }
}

async fn rpc_list_mcp_servers(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (_, is_proto) = match decode_connect_unary::<ListMcpServersRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    match st.store.list_mcp_servers() {
        Ok(mcp_servers) => encode_connect_unary(&ListMcpServersResponse { mcp_servers }, is_proto),
        Err(e) => connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e),
    }
}

async fn rpc_upsert_mcp_server(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (req, is_proto) = match decode_connect_unary::<UpsertMcpServerRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let Some(spec) = req.mcp_server else {
        return connect_err(StatusCode::BAD_REQUEST, "invalid_argument", "mcp_server required");
    };
    match st.store.upsert_mcp_server(spec) {
        Ok(saved) => {
            encode_connect_unary(&UpsertMcpServerResponse { mcp_server: Some(saved) }, is_proto)
        }
        Err(e) => connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e),
    }
}

async fn rpc_delete_mcp_server(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (req, is_proto) = match decode_connect_unary::<DeleteMcpServerRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    match st.store.delete_mcp_server(&req.mcp_id) {
        Ok(()) => encode_connect_unary(&DeleteMcpServerResponse { ok: true }, is_proto),
        Err(e) => connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e),
    }
}

// --- ExecutionService Handlers ---

async fn rpc_submit_turn(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (req, is_proto) = match decode_connect_unary::<SubmitTurnRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };

    let run_id = Uuid::new_v4().to_string();
    let now = now_ms();

    let bundle = if let Some(mut inline) = req.inline_dispatch {
        inline.run_id = run_id.clone();
        if inline.session_id.is_empty() {
            if let Ok(sess) = st.store.create_session(&inline.project_id, "本地会话") {
                inline.session_id = sess.summary.map(|s| s.id).unwrap_or_default();
            }
        }
        inline
    } else {
        let Some(mut user_input) = req.user_input else {
            return connect_err(StatusCode::BAD_REQUEST, "invalid_argument", "user_input required");
        };
        if user_input.id.is_empty() {
            user_input.id = Uuid::new_v4().to_string();
        }
        if user_input.role.is_empty() {
            user_input.role = "user".to_string();
        }
        if user_input.created_at_unix_ms == 0 {
            user_input.created_at_unix_ms = now;
        }

        let mut project_id = if req.project_id.trim().is_empty() {
            "default".to_string()
        } else {
            req.project_id.trim().to_string()
        };

        let sess = if req.session_id.trim().is_empty() {
            match st.store.create_session(&project_id, "新会话") {
                Ok(s) => s,
                Err(e) => return connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e),
            }
        } else {
            match st.store.get_session(req.session_id.trim()) {
                Ok(Some(s)) => {
                    if let Some(sum) = &s.summary {
                        if !sum.project_id.is_empty() {
                            project_id = sum.project_id.clone();
                        }
                    }
                    s
                }
                Ok(None) => return connect_err(StatusCode::NOT_FOUND, "not_found", "session not found"),
                Err(e) => return connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e),
            }
        };

        let session_id = sess
            .summary
            .as_ref()
            .map(|s| s.id.clone())
            .unwrap_or_default();

        let proj_opt = st.store.get_project(&project_id).ok().flatten();
        let main_prof_id = if !req.main_model_profile_id.is_empty() {
            req.main_model_profile_id.clone()
        } else {
            proj_opt
                .as_ref()
                .map(|(p, _)| p.default_model_profile_id.clone())
                .unwrap_or_default()
        };

        let main_ep = match st.store.resolve_model_endpoint(&main_prof_id) {
            Ok(ep) => ep,
            Err(e) => return connect_err(StatusCode::BAD_REQUEST, "failed_precondition", &e),
        };
        let eval_ep = if !req.evaluator_model_profile_id.is_empty() {
            st.store
                .resolve_model_endpoint(&req.evaluator_model_profile_id)
                .ok()
        } else {
            None
        };
        let light_ep = if !req.lightweight_model_profile_id.is_empty() {
            st.store
                .resolve_model_endpoint(&req.lightweight_model_profile_id)
                .ok()
        } else {
            None
        };

        let workspace = if req.workspace_override.is_some() {
            req.workspace_override
        } else if let Some((proj, git_secret)) = &proj_opt {
            if !proj.local_dir_path.trim().is_empty() {
                Some(WorkspaceSource {
                    kind: Some(workspace_source::Kind::LocalDirPath(
                        proj.local_dir_path.clone(),
                    )),
                })
            } else if !proj.default_repo_url.trim().is_empty() {
                Some(WorkspaceSource {
                    kind: Some(workspace_source::Kind::Git(GitWorkspace {
                        repo_url: proj.default_repo_url.clone(),
                        r#ref: proj.default_branch.clone(),
                        git_username: proj.git_username.clone(),
                        git_secret: git_secret.clone(),
                        base_diff_patch: sess.latest_diff_patch.clone(),
                        push_target_branch: String::new(),
                    })),
                })
            } else {
                Some(WorkspaceSource {
                    kind: Some(workspace_source::Kind::LocalDirPath(
                        st.store
                            .default_workspace_dir
                            .to_string_lossy()
                            .into_owned(),
                    )),
                })
            }
        } else {
            Some(WorkspaceSource {
                kind: Some(workspace_source::Kind::LocalDirPath(
                    st.store
                        .default_workspace_dir
                        .to_string_lossy()
                        .into_owned(),
                )),
            })
        };

        let memories = st.store.list_memories(&project_id).unwrap_or_default();
        let skills = st.store.list_skills(&project_id).unwrap_or_default();
        let mcps = st.store.list_mcp_servers().unwrap_or_default();
        let policy = req
            .policy_override
            .or_else(|| proj_opt.and_then(|(p, _)| p.default_policy))
            .unwrap_or(ExecutionPolicy {
                permission_mode: PermissionMode::Ask as i32,
                max_rounds: 40,
                interrupt_timeout_sec: 1800,
                checkpoints_enabled: true,
                sandbox: Some(SandboxPolicy {
                    enabled: true,
                    allow_network: false,
                    ..Default::default()
                }),
                ..Default::default()
            });

        let _ = st
            .store
            .mark_session_turn_started(&session_id, &run_id, &user_input);

        TaskDispatchBundle {
            tenant_id: "local".to_string(),
            project_id,
            session_id,
            run_id: run_id.clone(),
            target: None,
            workspace,
            history_messages: sess.messages,
            todos: sess.todos,
            user_input: Some(user_input),
            memories,
            skills,
            mcp_servers: mcps,
            acp_agents: Vec::new(),
            models: Some(ModelRouting {
                main: Some(main_ep),
                evaluator: eval_ep,
                lightweight: light_ep,
            }),
            policy: Some(policy),
            artifact_upload_base_url: String::new(),
            artifact_upload_token: String::new(),
        }
    };

    let session_id = bundle.session_id.clone();
    let rec = RunRecord {
        run_id: run_id.clone(),
        session_id: session_id.clone(),
        project_id: bundle.project_id.clone(),
        worker_id: "local".to_string(),
        status: RunStatus::Running as i32,
        error_message: String::new(),
        started_at_unix_ms: now,
        finished_at_unix_ms: 0,
        latest_seq: 0,
    };
    if let Err(e) = st.store.create_run(&rec) {
        return connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e);
    }

    let (btx, _) = broadcast::channel::<RunEvent>(1024);
    st.event_channels.insert(run_id.clone(), btx.clone());
    let cancel = CancellationToken::new();
    st.active_cancels.insert(run_id.clone(), cancel.clone());

    let st_for_task = Arc::clone(&st);
    let run_id_for_task = run_id.clone();
    tokio::spawn(async move {
        let store_sink = Arc::clone(&st_for_task.store);
        let tx_sink = btx.clone();
        let commit = execute_stateless_run(
            bundle,
            "local".to_string(),
            st_for_task.llm.clone(),
            st_for_task.interrupts.clone(),
            cancel,
            move |ev| {
                let _ = store_sink.append_run_event(&ev);
                let _ = tx_sink.send(ev);
            },
        )
        .await;
        let _ = st_for_task.store.commit_run(&commit);
        st_for_task.active_cancels.remove(&run_id_for_task);
        st_for_task.event_channels.remove(&run_id_for_task);
    });

    encode_connect_unary(
        &SubmitTurnResponse {
            run_id,
            session_id,
            status: RunStatus::Running as i32,
            api_version: API_VERSION.to_string(),
        },
        is_proto,
    )
}

async fn rpc_subscribe_run_events(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (req, is_proto) = match decode_connect_unary::<SubscribeRunEventsRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    if req.run_id.trim().is_empty() {
        return connect_err(StatusCode::BAD_REQUEST, "invalid_argument", "run_id required");
    }

    let live_rx = st
        .event_channels
        .get(&req.run_id)
        .map(|entry| entry.value().subscribe());

    let history = st
        .store
        .list_run_events_after(&req.run_id, req.after_seq)
        .unwrap_or_default();

    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, Infallible>>(256);

    tokio::spawn(async move {
        let mut last_seq = req.after_seq;
        let mut saw_terminal = false;

        for ev in history {
            if ev.seq <= last_seq {
                continue;
            }
            last_seq = ev.seq;
            let term = is_terminal(&ev);
            let payload = if is_proto {
                ev.encode_to_vec()
            } else {
                serde_json::to_vec(&ev).unwrap_or_default()
            };
            if tx.send(Ok(encode_connect_stream_frame(0x00, &payload))).await.is_err() {
                return;
            }
            if term {
                saw_terminal = true;
                break;
            }
        }

        if !saw_terminal {
            if let Some(rx_live) = live_rx {
                let mut bstream = BroadcastStream::new(rx_live);
                while let Some(Ok(ev)) = bstream.next().await {
                    if ev.seq <= last_seq {
                        continue;
                    }
                    last_seq = ev.seq;
                    let term = is_terminal(&ev);
                    let payload = if is_proto {
                        ev.encode_to_vec()
                    } else {
                        serde_json::to_vec(&ev).unwrap_or_default()
                    };
                    if tx.send(Ok(encode_connect_stream_frame(0x00, &payload))).await.is_err() {
                        return;
                    }
                    if term {
                        break;
                    }
                }
            }
        }

        // Send Connect EndStreamResponse frame (flags = 0x02)
        let _ = tx.send(Ok(encode_connect_stream_frame(0x02, b"{}"))).await;
    });

    let content_type = if is_proto {
        "application/connect+proto"
    } else {
        "application/connect+json"
    };
    let stream_body = Body::from_stream(tokio_stream::wrappers::ReceiverStream::new(rx));
    (
        StatusCode::OK,
        [(axum::http::header::CONTENT_TYPE, content_type)],
        stream_body,
    )
        .into_response()
}

async fn rpc_resolve_interrupt(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (req, is_proto) = match decode_connect_unary::<ResolveInterruptRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let Some(res) = req.resolution else {
        return connect_err(StatusCode::BAD_REQUEST, "invalid_argument", "resolution required");
    };
    let ok = st.interrupts.resolve(res);
    encode_connect_unary(&ResolveInterruptResponse { ok }, is_proto)
}

async fn rpc_cancel_run(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (req, is_proto) = match decode_connect_unary::<CancelRunRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let ok = if let Some((_, tok)) = st.active_cancels.remove(&req.run_id) {
        tok.cancel();
        true
    } else {
        false
    };
    encode_connect_unary(&CancelRunResponse { ok }, is_proto)
}

async fn rpc_get_run(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (req, is_proto) = match decode_connect_unary::<GetRunRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    match st.store.get_run(&req.run_id) {
        Ok(Some(run)) => encode_connect_unary(&GetRunResponse { run: Some(run) }, is_proto),
        Ok(None) => connect_err(StatusCode::NOT_FOUND, "not_found", "run not found"),
        Err(e) => connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e),
    }
}

async fn rpc_list_runs(
    State(st): State<Arc<DaemonState>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let (req, is_proto) = match decode_connect_unary::<ListRunsRequest>(&headers, &body) {
        Ok(v) => v,
        Err(r) => return r,
    };
    match st.store.list_runs(&req.session_id, req.limit) {
        Ok(runs) => encode_connect_unary(&ListRunsResponse { runs }, is_proto),
        Err(e) => connect_err(StatusCode::INTERNAL_SERVER_ERROR, "internal", &e),
    }
}

fn is_terminal(ev: &RunEvent) -> bool {
    match &ev.payload {
        Some(run_event::Payload::RunCompleted(_)) | Some(run_event::Payload::RunFailed(_)) => true,
        Some(run_event::Payload::StatusChanged(sc)) => matches!(
            RunStatus::try_from(sc.status).unwrap_or(RunStatus::Unspecified),
            RunStatus::Completed
                | RunStatus::Failed
                | RunStatus::Cancelled
                | RunStatus::FailedWorkerLost
        ),
        _ => false,
    }
}
