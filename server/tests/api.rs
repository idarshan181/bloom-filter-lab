use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use bloom_filter_lab::lab::{BloomLab, Config};
use bloom_filter_lab::store::MemStore;
use http_body_util::BodyExt;
use rand::SeedableRng;
use rand::rngs::StdRng;
use serde_json::Value;
use tower::ServiceExt;

fn lab() -> Arc<BloomLab> {
    lab_with(Arc::new(MemStore::new()), 1_000)
}

fn lab_with(store: Arc<MemStore>, expected_elements: u64) -> Arc<BloomLab> {
    Arc::new(BloomLab::new(
        store,
        Config {
            expected_elements,
            false_positive_rate: 0.01,
        },
        StdRng::seed_from_u64(7),
    ))
}

fn app(lab: &Arc<BloomLab>) -> Router {
    bloom_filter_lab::router(lab.clone(), "../viz".into())
}

async fn get(app: &Router, uri: &str) -> (StatusCode, Value) {
    let res = app
        .clone()
        .oneshot(Request::get(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let body = res.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

#[tokio::test]
async fn init_status_reports_phase_before_init_runs() {
    let (status, json) = get(&app(&lab()), "/api/init-status").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["phase"], "checking");
    assert_eq!(json["message"], "Checking username dataset…");
    assert_eq!(json["progress_current"], 0);
    assert_eq!(json["progress_total"], 0);
    assert_eq!(json["ready"], false);
}

#[tokio::test]
async fn init_status_reports_ready_after_init() {
    let lab = lab();
    lab.init().await;
    let (_, json) = get(&app(&lab), "/api/init-status").await;

    assert_eq!(json["phase"], "ready");
    assert_eq!(json["ready"], true);
    assert_eq!(json["progress_total"], 1_000);
}

async fn send(app: &Router, method: &str, uri: &str, body: &str) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn ready_app() -> Router {
    let lab = lab();
    lab.init().await;
    app(&lab)
}

#[tokio::test]
async fn api_calls_return_503_before_ready() {
    let app = app(&lab());
    for (method, uri, body) in [
        ("GET", "/api/stats", ""),
        ("GET", "/api/bits", ""),
        ("POST", "/api/search", r#"{"username":"a"}"#),
        ("POST", "/api/insert", r#"{"username":"a"}"#),
    ] {
        let (status, json) = send(&app, method, uri, body).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
        assert_eq!(json["detail"], "Bloom filter not ready");
    }
}

#[tokio::test]
async fn bad_usernames_and_bodies_are_400_not_422() {
    let app = ready_app().await;
    let long = format!(r#"{{"username":"{}"}}"#, "a".repeat(129));
    for uri in ["/api/search", "/api/insert"] {
        // Postgres text cannot hold NUL, so it must be rejected here, not fail in the database.
        let nul = r#"{"username":"a\u0000b"}"#;
        for body in [r#"{"username":""}"#, long.as_str(), nul, "not json", "{}"] {
            let (status, json) = send(&app, "POST", uri, body).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{uri} {body}");
            assert!(json["detail"].is_string());
        }
    }
    // 128 multi-byte characters are valid: length counts chars, not bytes.
    let ok = format!(r#"{{"username":"{}"}}"#, "é".repeat(128));
    assert_eq!(
        send(&app, "POST", "/api/search", &ok).await.0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn insert_returns_201_then_409() {
    let app = ready_app().await;
    let (status, json) = send(&app, "POST", "/api/insert", r#"{"username":"fresh_name"}"#).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(json["positions"].as_array().unwrap().len(), 7);
    assert_eq!(json["previous"].as_array().unwrap().len(), 7);
    assert_eq!(json["now"], serde_json::json!([1, 1, 1, 1, 1, 1, 1]));

    let (status, json) = send(&app, "POST", "/api/insert", r#"{"username":"fresh_name"}"#).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(json["detail"], "Username already exists");
}

#[tokio::test]
async fn search_result_has_the_brief_field_names() {
    let app = ready_app().await;
    let (status, json) = send(&app, "POST", "/api/search", r#"{"username":"user_000001"}"#).await;
    assert_eq!(status, StatusCode::OK);
    for key in [
        "username",
        "digest_hex",
        "h1",
        "h2",
        "positions",
        "values",
        "first_zero_index",
        "db_queried",
        "db_found",
        "result",
        "bloom_ms",
        "db_ms",
        "sql",
    ] {
        assert!(json.get(key).is_some(), "missing {key}");
    }
    assert_eq!(json["result"], "taken");
    assert_eq!(
        json["sql"],
        "SELECT 1 FROM usernames WHERE username = $1 LIMIT 1"
    );
    assert_eq!(json["first_zero_index"], Value::Null);
}

#[tokio::test]
async fn stats_has_the_brief_shape() {
    let app = ready_app().await;
    send(&app, "POST", "/api/search", r#"{"username":"user_000001"}"#).await;
    let (status, json) = get(&app, "/api/stats").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["database_count"], 1_000);
    for key in ["n", "p", "m", "k", "bits_set", "occupancy_percent"] {
        assert!(json["filter"].get(key).is_some(), "filter.{key}");
    }
    for key in [
        "total_lookups",
        "db_queries",
        "db_skipped",
        "false_positives",
        "avg_bloom_ms",
        "avg_db_ms",
    ] {
        assert!(json["metrics"].get(key).is_some(), "metrics.{key}");
    }
    assert_eq!(json["metrics"]["total_lookups"], 1);
}

#[tokio::test]
async fn bits_defaults_and_caps() {
    let app = ready_app().await;
    let (_, stats) = get(&app, "/api/stats").await;
    let m = stats["filter"]["m"].as_u64().unwrap();

    let (status, json) = get(&app, "/api/bits").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        (json["offset"].as_u64(), json["limit"].as_u64()),
        (Some(0), Some(m.min(16_000)))
    );
    assert_eq!(json["total_bits"].as_u64(), Some(m));
    assert_eq!(
        json["bits"].as_str().unwrap().len(),
        (m.min(16_000).div_ceil(8) as usize).div_ceil(3) * 4
    );

    // limit above 64,000 is capped; an offset past the end is clamped to the last bit.
    let (_, json) = get(&app, "/api/bits?offset=99999999&limit=999999").await;
    assert_eq!(
        (json["offset"].as_u64(), json["limit"].as_u64()),
        (Some(m - 1), Some(1))
    );
}

#[tokio::test]
async fn benchmark_validates_iterations() {
    let app = ready_app().await;
    for body in [
        r#"{"username":"user_000001","iterations":0}"#,
        r#"{"username":"user_000001","iterations":501}"#,
        r#"{"username":""}"#,
    ] {
        let (status, json) = send(&app, "POST", "/api/demo/benchmark", body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(json["detail"].is_string());
    }
    for body in [
        r#"{"username":"user_000001"}"#,
        r#"{"username":"user_000001","iterations":500}"#,
    ] {
        let (status, json) = send(&app, "POST", "/api/demo/benchmark", body).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(json["direct_db_avg_ms"].is_number() && json["bloom_path_avg_ms"].is_number());
    }
}

#[tokio::test]
async fn demo_routes_return_names() {
    let app = ready_app().await;
    let (status, json) = get(&app, "/api/demo/random-existing").await;
    assert_eq!(status, StatusCode::OK);
    assert!(json["username"].as_str().unwrap().starts_with("user_"));

    let (status, json) = get(&app, "/api/demo/random-absent").await;
    assert_eq!(status, StatusCode::OK);
    assert!(json["username"].as_str().unwrap().starts_with("absent_"));

    // Sized for 1,000 names at 1%: a false positive is likely within 5,000 tries, but not guaranteed, so allow 404.
    let (status, json) = send(&app, "POST", "/api/demo/false-positive", "").await;
    match status {
        StatusCode::OK => {
            assert!(json["username"].as_str().unwrap().starts_with("fp_probe_"));
            assert!(json["attempts"].as_u64().unwrap() >= 1);
        }
        other => assert_eq!(other, StatusCode::NOT_FOUND),
    }
}

#[tokio::test]
async fn demo_routes_return_503_before_ready() {
    let app = app(&lab());
    for (method, uri) in [
        ("GET", "/api/demo/random-existing"),
        ("GET", "/api/demo/random-absent"),
        ("POST", "/api/demo/false-positive"),
    ] {
        assert_eq!(
            send(&app, method, uri, "").await.0,
            StatusCode::SERVICE_UNAVAILABLE,
            "{uri}"
        );
    }
    let body = r#"{"username":"a"}"#;
    assert_eq!(
        send(&app, "POST", "/api/demo/benchmark", body).await.0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[tokio::test]
async fn bits_default_and_cap_on_a_large_filter() {
    // 10,000 names at 1% gives m of about 96,000, above the 64,000 cap.
    let lab = lab_with(Arc::new(MemStore::new()), 10_000);
    lab.init().await;
    let app = app(&lab);
    let (_, json) = get(&app, "/api/bits").await;
    assert!(json["total_bits"].as_u64().unwrap() > 64_000);
    assert_eq!(
        (json["offset"].as_u64(), json["limit"].as_u64()),
        (Some(0), Some(16_000))
    );
    let (_, json) = get(&app, "/api/bits?limit=100000").await;
    assert_eq!(
        (json["offset"].as_u64(), json["limit"].as_u64()),
        (Some(0), Some(64_000))
    );
}

#[tokio::test]
async fn bad_bits_query_is_json_400() {
    let app = ready_app().await;
    for uri in [
        "/api/bits?offset=-1",
        "/api/bits?offset=abc",
        "/api/bits?limit=x",
    ] {
        let (status, json) = get(&app, uri).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
        assert!(json["detail"].is_string(), "{uri}");
    }
}

#[tokio::test]
async fn store_failure_is_a_generic_500() {
    let store = Arc::new(MemStore::new());
    let lab = lab_with(store.clone(), 1_000);
    lab.init().await;
    let app = app(&lab);
    store.break_now("password=hunter2 connection refused");

    // A seeded name has all bits set, so search reaches the store.
    let req = Request::post("/api/search")
        .header("content-type", "application/json")
        .body(Body::from(r#"{"username":"user_000001"}"#))
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let body = res.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&body[..], br#"{"detail":"Internal error"}"#);
    assert!(!String::from_utf8_lossy(&body).contains("hunter2"));
}
