//! HTTP layer: translates requests into BloomLab calls and errors into status codes.

use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{FromRequest, FromRequestParts, Query, Request, State};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;
use tower_http::services::ServeDir;

use crate::filter::Insert;
use crate::lab::{
    Benchmark, BloomLab, FalsePositive, InitStatus, LabError, MAX_PROBE_ATTEMPTS, SearchResult,
    Stats,
};

type Lab = State<Arc<BloomLab>>;

const BITS_DEFAULT_LIMIT: u64 = 16_000;
const BITS_MAX_LIMIT: u64 = 64_000;

pub fn router(lab: Arc<BloomLab>, viz_dir: PathBuf) -> Router {
    Router::new()
        .route("/api/init-status", get(init_status))
        .route("/api/stats", get(stats))
        .route("/api/bits", get(bits))
        .route("/api/search", post(search))
        .route("/api/insert", post(insert))
        .route("/api/demo/false-positive", post(false_positive))
        .route("/api/demo/random-existing", get(random_existing))
        .route("/api/demo/random-absent", get(random_absent))
        .route("/api/demo/benchmark", post(benchmark))
        .fallback_service(ServeDir::new(viz_dir))
        .with_state(lab)
}

pub enum ApiError {
    BadRequest(String),
    NotFound(String),
    Lab(LabError),
}

impl From<LabError> for ApiError {
    fn from(e: LabError) -> Self {
        ApiError::Lab(e)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, detail) = match self {
            ApiError::BadRequest(m) => (StatusCode::BAD_REQUEST, m),
            ApiError::NotFound(m) => (StatusCode::NOT_FOUND, m),
            ApiError::Lab(LabError::NotReady) => (
                StatusCode::SERVICE_UNAVAILABLE,
                "Bloom filter not ready".into(),
            ),
            ApiError::Lab(LabError::Duplicate) => {
                (StatusCode::CONFLICT, "Username already exists".into())
            }
            ApiError::Lab(LabError::NotFound) => (StatusCode::NOT_FOUND, "Not found".into()),
            ApiError::Lab(LabError::Store(e)) => {
                // Log the cause; the client only ever sees a generic message.
                tracing::error!("store error: {e:#}");
                (StatusCode::INTERNAL_SERVER_ERROR, "Internal error".into())
            }
        };
        (status, Json(json!({ "detail": detail }))).into_response()
    }
}

/// `Json` whose rejections are 400 `{"detail": ...}` instead of axum's 415/422.
pub struct ApiJson<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for ApiJson<T> {
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, ApiError> {
        match Json::<T>::from_request(req, state).await {
            Ok(Json(v)) => Ok(ApiJson(v)),
            Err(rej) => Err(ApiError::BadRequest(rej.body_text())),
        }
    }
}

/// `Query` whose rejections are 400 `{"detail": ...}` instead of axum's plain text.
pub struct ApiQuery<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequestParts<S> for ApiQuery<T> {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiError> {
        match Query::<T>::from_request_parts(parts, state).await {
            Ok(Query(v)) => Ok(ApiQuery(v)),
            Err(rej) => Err(ApiError::BadRequest(rej.body_text())),
        }
    }
}

#[derive(Deserialize)]
struct UsernameBody {
    username: String,
}

impl UsernameBody {
    /// Length counts characters, not bytes. NUL is rejected because Postgres text cannot store it.
    fn validated(self) -> Result<String, ApiError> {
        if self.username.contains('\0') {
            return Err(ApiError::BadRequest(
                "Username must not contain NUL characters".into(),
            ));
        }
        match self.username.chars().count() {
            1..=128 => Ok(self.username),
            _ => Err(ApiError::BadRequest(
                "Username must be 1-128 characters".into(),
            )),
        }
    }
}

async fn init_status(State(lab): Lab) -> Json<InitStatus> {
    Json(lab.init_status())
}

async fn stats(State(lab): Lab) -> Result<Json<Stats>, ApiError> {
    Ok(Json(lab.stats().await?))
}

#[derive(Deserialize)]
struct BitsQuery {
    offset: Option<u64>,
    limit: Option<u64>,
}

async fn bits(
    State(lab): Lab,
    ApiQuery(q): ApiQuery<BitsQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let limit = q.limit.unwrap_or(BITS_DEFAULT_LIMIT).min(BITS_MAX_LIMIT);
    let w = lab.bits(q.offset.unwrap_or(0), limit)?;
    Ok(Json(json!({
        "offset": w.offset,
        "limit": w.limit,
        "total_bits": w.total_bits,
        "bits": STANDARD.encode(w.bytes),
    })))
}

async fn search(
    State(lab): Lab,
    ApiJson(body): ApiJson<UsernameBody>,
) -> Result<Json<SearchResult>, ApiError> {
    Ok(Json(lab.search(&body.validated()?).await?))
}

async fn insert(
    State(lab): Lab,
    ApiJson(body): ApiJson<UsernameBody>,
) -> Result<(StatusCode, Json<Insert>), ApiError> {
    Ok((
        StatusCode::CREATED,
        Json(lab.insert(&body.validated()?).await?),
    ))
}

async fn false_positive(State(lab): Lab) -> Result<Json<FalsePositive>, ApiError> {
    match lab.find_false_positive().await {
        Err(LabError::NotFound) => Err(ApiError::NotFound(format!(
            "No false positive found after {MAX_PROBE_ATTEMPTS} attempts"
        ))),
        other => Ok(Json(other?)),
    }
}

async fn random_existing(State(lab): Lab) -> Result<Json<serde_json::Value>, ApiError> {
    Ok(Json(json!({ "username": lab.random_existing().await? })))
}

async fn random_absent(State(lab): Lab) -> Result<Json<serde_json::Value>, ApiError> {
    Ok(Json(json!({ "username": lab.random_absent()? })))
}

#[derive(Deserialize)]
struct BenchmarkBody {
    username: String,
    iterations: Option<u32>,
}

async fn benchmark(
    State(lab): Lab,
    ApiJson(body): ApiJson<BenchmarkBody>,
) -> Result<Json<Benchmark>, ApiError> {
    let iterations = body.iterations.unwrap_or(50);
    if !(1..=500).contains(&iterations) {
        return Err(ApiError::BadRequest("iterations must be 1-500".into()));
    }
    let username = UsernameBody {
        username: body.username,
    }
    .validated()?;
    Ok(Json(lab.benchmark(&username, iterations).await?))
}
