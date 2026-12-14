//! HTTP-level tests for the official provider against a local mock server.
//! These use recorded-shape fixtures; no network access is required.

use std::sync::Arc;

use serde_json::json;
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};
use ynh_providers::youtube::YoutubeDataApiProvider;
use ynh_providers::{ProviderConfig, ProviderError, QuotaTracker, SearchRequest, YoutubeProvider};

fn config(server: &MockServer, quota: u64) -> ProviderConfig {
    ProviderConfig {
        http: reqwest::Client::new(),
        api_key: Some("test-key".into()),
        base_url: server.uri(),
        request_timeout: std::time::Duration::from_secs(10),
        max_response_bytes: 1024 * 1024,
        requests_per_second: 50,
        quota: Arc::new(QuotaTracker::new(quota, 0)),
        search_quota: Arc::new(QuotaTracker::new(100, 0)),
        extractor_binary: None,
        max_extractor_processes: 2,
    }
}

fn provider(server: &MockServer, quota: u64) -> YoutubeDataApiProvider {
    YoutubeDataApiProvider::new(config(server, quota)).unwrap()
}

fn search_item(video: &str, channel: &str) -> serde_json::Value {
    json!({
        "kind": "youtube#searchResult",
        "id": {"kind": "youtube#video", "videoId": video},
        "snippet": {
            "publishedAt": "2024-05-01T10:00:00Z",
            "channelId": channel,
            "title": "Rock &amp; Roll",
            "description": "d",
            "thumbnails": {"medium": {"url": "https://i.ytimg.com/vi/x/mqdefault.jpg"}},
            "channelTitle": "Chan",
            "liveBroadcastContent": "none"
        }
    })
}

const CH1: &str = "UC_x5XG1OV2P6uZZ5FSM9Ttw";
const CH2: &str = "UCaaaaaaaaaaaaaaaaaaaaaa";

#[tokio::test]
async fn search_pagination_and_normalization() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/search"))
        .and(query_param("q", "rock music"))
        .and(query_param("key", "test-key"))
        .and(query_param("regionCode", "US"))
        .respond_with(|req: &wiremock::Request| {
            let has_token = req.url.query_pairs().any(|(k, _)| k == "pageToken");
            if has_token {
                ResponseTemplate::new(200).set_body_json(json!({
                    "items": [search_item("bbbbbbbbbbb", CH2)],
                    "pageInfo": {"totalResults": 2}
                }))
            } else {
                ResponseTemplate::new(200).set_body_json(json!({
                    "nextPageToken": "CAEQAA",
                    "items": [search_item("aaaaaaaaaaa", CH1), {"id": {"videoId": "bad"}}],
                    "pageInfo": {"totalResults": 2}
                }))
            }
        })
        .mount(&server)
        .await;

    let p = provider(&server, 10_000);
    let mut req = SearchRequest {
        query: "rock music".into(),
        region_code: Some("US".into()),
        max_results: 50,
        ..Default::default()
    };
    let page1 = p.search_videos(&req).await.unwrap();
    assert_eq!(page1.items.len(), 1, "malformed item is dropped");
    assert_eq!(page1.items[0].title, "Rock & Roll");
    assert_eq!(
        page1.items[0].view_count, None,
        "search results carry no statistics"
    );
    assert_eq!(page1.next_page_token.as_deref(), Some("CAEQAA"));
    req.page_token = page1.next_page_token;
    let page2 = p.search_videos(&req).await.unwrap();
    assert_eq!(page2.items[0].youtube_id, "bbbbbbbbbbb");
    assert_eq!(page2.next_page_token, None);
    assert_eq!(p.quota_status().used_units, 0);
    assert_eq!(p.quota_status().search.unwrap().used_calls, 2);
}

#[tokio::test]
async fn quota_exceeded_is_reported_and_sticky() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/channels"))
        .respond_with(ResponseTemplate::new(403).set_body_json(json!({
            "error": {"code": 403, "message": "The request cannot be completed because you have exceeded your quota.",
                      "errors": [{"reason": "quotaExceeded", "domain": "youtube.quota"}]}
        })))
        .expect(1)
        .mount(&server)
        .await;
    let p = provider(&server, 10_000);
    let ids = vec![CH1.to_string()];
    assert_eq!(
        p.get_channels(&ids).await,
        Err(ProviderError::QuotaExhausted)
    );
    // Subsequent calls fail locally without hitting the server.
    assert_eq!(
        p.get_channels(&ids).await,
        Err(ProviderError::QuotaExhausted)
    );
    assert!(p.quota_status().exhausted);
}

#[tokio::test]
async fn local_search_quota_blocks_search_but_allows_metadata() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/search"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"items": []})))
        .expect(0)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/channels"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"items": []})))
        .expect(1)
        .mount(&server)
        .await;
    let mut cfg = config(&server, 50);
    cfg.search_quota = Arc::new(QuotaTracker::new(1, 1));
    let p = YoutubeDataApiProvider::new(cfg).unwrap();
    let req = SearchRequest {
        query: "x".into(),
        max_results: 5,
        ..Default::default()
    };
    assert_eq!(
        p.search_videos(&req).await,
        Err(ProviderError::QuotaExhausted)
    );
    p.get_channels(&[CH1.into()]).await.unwrap();
    assert_eq!(p.quota_status().used_units, 1);
}

#[tokio::test]
async fn transient_error_costs_one_request_and_is_left_to_the_job_queue() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/videos"))
        .respond_with(ResponseTemplate::new(503))
        .up_to_n_times(1)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/videos"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "items": [{
                "id": "aaaaaaaaaaa",
                "snippet": {"channelId": CH1, "title": "t", "publishedAt": "2024-01-01T00:00:00Z"},
                "contentDetails": {"duration": "PT10M"},
                "statistics": {"viewCount": "1000", "likeCount": "10"}
            }]
        })))
        .mount(&server)
        .await;
    let p = provider(&server, 10_000);
    let ids = ["aaaaaaaaaaa".to_string(), "not-valid-id!".to_string()];
    assert!(matches!(
        p.get_videos(&ids).await,
        Err(ProviderError::Transient(_))
    ));
    assert_eq!(p.quota_status().used_units, 1);
    let videos = p.get_videos(&ids).await.unwrap();
    assert_eq!(videos.len(), 1);
    assert_eq!(videos[0].view_count, Some(1000));
    assert_eq!(videos[0].comment_count, None);
    assert_eq!(videos[0].duration_seconds, Some(600));
    assert_eq!(p.quota_status().used_units, 2);
}

#[tokio::test]
async fn breaker_stops_calling_a_failing_provider() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(500))
        .expect(5)
        .mount(&server)
        .await;
    let p = provider(&server, 10_000);
    let ids = ["aaaaaaaaaaa".to_string()];
    for _ in 0..5 {
        assert!(matches!(
            p.get_videos(&ids).await,
            Err(ProviderError::Transient(_))
        ));
    }
    assert_eq!(p.get_videos(&ids).await, Err(ProviderError::CircuitOpen));
    assert_eq!(
        p.quota_status().used_units,
        5,
        "rejected requests spend no quota"
    );
}

#[tokio::test]
async fn request_timeout_applies_per_request() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"items": []}))
                .set_delay(std::time::Duration::from_secs(5)),
        )
        .mount(&server)
        .await;
    let mut cfg = config(&server, 10_000);
    cfg.request_timeout = std::time::Duration::from_millis(200);
    let p = YoutubeDataApiProvider::new(cfg).unwrap();
    let started = std::time::Instant::now();
    assert_eq!(
        p.get_videos(&["aaaaaaaaaaa".to_string()]).await,
        Err(ProviderError::Timeout)
    );
    assert!(started.elapsed() < std::time::Duration::from_secs(3));
}

#[tokio::test]
async fn invalid_key_and_size_limit() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/videos"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "error": {"code": 400, "message": "API key not valid. Please pass a valid API key.",
                      "errors": [{"reason": "badRequest"}]}
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/channels"))
        .respond_with(ResponseTemplate::new(200).set_body_string("x".repeat(2 * 1024 * 1024)))
        .mount(&server)
        .await;
    let p = provider(&server, 10_000);
    assert_eq!(
        p.check_connection().await,
        Err(ProviderError::InvalidCredentials)
    );
    assert!(matches!(
        p.get_channels(&[CH1.to_string()]).await,
        Err(ProviderError::ResponseTooLarge(_))
    ));
}

#[tokio::test]
async fn connection_check_requires_video_data_and_uses_the_metadata_bucket() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/videos"))
        .and(query_param("id", "jNQXAC9IVRw"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"items": []})))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/videos"))
        .and(query_param("id", "jNQXAC9IVRw"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"items": [{"id": "jNQXAC9IVRw"}]})),
        )
        .expect(1)
        .mount(&server)
        .await;
    let provider = provider(&server, 10);
    assert!(matches!(
        provider.check_connection().await,
        Err(ProviderError::Malformed(_))
    ));
    provider.check_connection().await.unwrap();
    let quota = provider.quota_status();
    assert_eq!(quota.used_units, 2);
    assert_eq!(quota.search.unwrap().used_calls, 0);
}

#[test]
fn missing_key_is_not_configured() {
    let err = YoutubeDataApiProvider::new(ProviderConfig {
        http: reqwest::Client::new(),
        api_key: None,
        base_url: "http://localhost".into(),
        request_timeout: std::time::Duration::from_secs(1),
        max_response_bytes: 1024,
        requests_per_second: 1,
        quota: Arc::new(QuotaTracker::new(1, 0)),
        search_quota: Arc::new(QuotaTracker::new(100, 0)),
        extractor_binary: None,
        max_extractor_processes: 1,
    })
    .err()
    .unwrap();
    assert!(matches!(err, ProviderError::NotConfigured(_)));
}
