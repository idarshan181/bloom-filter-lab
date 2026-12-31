//! Real Postgres 18 via testcontainers. Run with `make test-int`; ignored in `make test` (needs Docker, seeds 1M rows).

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use bloom_filter_lab::lab::{BloomLab, Config, LabError};
use bloom_filter_lab::store::{Inserted, PgStore, UsernameStore};
use http_body_util::BodyExt;
use rand::SeedableRng;
use rand::rngs::StdRng;
use serde_json::Value;
use testcontainers_modules::postgres::Postgres;
use testcontainers_modules::testcontainers::{ContainerAsync, ImageExt, runners::AsyncRunner};
use tower::ServiceExt;

async fn start_postgres() -> (ContainerAsync<Postgres>, Arc<PgStore>) {
    let container = Postgres::default()
        .with_tag("18-alpine")
        .start()
        .await
        .expect("start postgres (is Docker running?)");
    let port = container.get_host_port_ipv4(5432).await.unwrap();
    let store = PgStore::connect(&format!(
        "postgres://postgres:postgres@127.0.0.1:{port}/postgres"
    ))
    .unwrap();
    store.prepare().await.unwrap();
    (container, Arc::new(store))
}

fn lab_on(store: Arc<PgStore>) -> Arc<BloomLab> {
    let cfg = Config {
        expected_elements: 1_000_000,
        false_positive_rate: 0.01,
    };
    Arc::new(BloomLab::new(store, cfg, StdRng::seed_from_u64(7)))
}

async fn call(app: &Router, method: &str, uri: &str, body: &str) -> (StatusCode, Value, Duration) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let start = Instant::now();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let elapsed = start.elapsed();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        elapsed,
    )
}

#[tokio::test]
#[ignore = "needs Docker"]
async fn seeds_one_million_names_once() {
    let (_pg, store) = start_postgres().await;

    let start = Instant::now();
    store.seed(1_000_000, &|_| {}).await.unwrap();
    assert!(
        start.elapsed() < Duration::from_secs(30),
        "seeding took {:?}",
        start.elapsed()
    );
    assert_eq!(store.count().await.unwrap(), 1_000_000);

    // Second run: count already meets the target, so nothing is copied or inserted.
    let start = Instant::now();
    store
        .seed(1_000_000, &|_| panic!("seed should be skipped"))
        .await
        .unwrap();
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(store.count().await.unwrap(), 1_000_000);

    assert_eq!(
        store.insert("user_000001").await.unwrap(),
        Inserted::Duplicate
    );
    assert_eq!(store.insert("brand_new").await.unwrap(), Inserted::Inserted);
    assert_eq!(store.count().await.unwrap(), 1_000_001);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs Docker"]
async fn full_stack_over_real_postgres() {
    let (_pg, store) = start_postgres().await;
    let lab = lab_on(store);
    let app = bloom_filter_lab::router(lab.clone(), "../viz".into());

    let init = tokio::spawn({
        let lab = lab.clone();
        async move { lab.init().await }
    });

    // init-status must stay quick while the background task seeds and builds.
    let mut polls_before_ready = 0;
    loop {
        let (status, json, took) = call(&app, "GET", "/api/init-status", "").await;
        assert_eq!(status, StatusCode::OK);
        assert!(
            took < Duration::from_millis(100),
            "init-status took {took:?} in phase {}",
            json["phase"]
        );
        if json["ready"] == true {
            break;
        }
        assert_ne!(json["phase"], "error", "{json}");
        polls_before_ready += 1;
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    init.await.unwrap();
    assert!(polls_before_ready > 0);

    // Full filter loaded: stats comes from memory.
    // Median of 10 calls, so one call stalled by a busy machine does not fail the check.
    let mut times = Vec::new();
    for _ in 0..10 {
        let (status, json, took) = call(&app, "GET", "/api/stats", "").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(json["database_count"], 1_000_000);
        times.push(took);
    }
    times.sort();
    assert!(
        times[5] < Duration::from_millis(5),
        "stats median took {:?}",
        times[5]
    );

    assert!(matches!(
        lab.insert("user_000001").await,
        Err(LabError::Duplicate)
    ));
    let (status, ..) = call(&app, "POST", "/api/insert", r#"{"username":"user_000001"}"#).await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, json, _) = call(&app, "GET", "/api/demo/random-existing", "").await;
    assert_eq!(status, StatusCode::OK);
    assert!(json["username"].as_str().unwrap().starts_with("user_"));

    let (_, json, _) = call(&app, "POST", "/api/search", r#"{"username":"user_000001"}"#).await;
    assert_eq!(json["result"], "taken");

    let long = format!(r#"{{"username":"{}"}}"#, "a".repeat(129));
    let (status, json, _) = call(&app, "POST", "/api/search", &long).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let detail = json["detail"].as_str().unwrap().to_lowercase();
    assert!(
        !["postgres", "sql", "varchar", "database", "relation"]
            .iter()
            .any(|w| detail.contains(w)),
        "{detail}"
    );
}
