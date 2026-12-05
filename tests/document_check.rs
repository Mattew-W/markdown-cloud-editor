use actix_web::{
    App,
    http::{StatusCode, header},
    test, web,
};
use chrono::{Duration, Utc};
use jsonwebtoken::{EncodingKey, Header, encode};
use markdown_cloud_editor::{
    auth::token::{AUDIENCE, Claims, ISSUER},
    state::AppState,
};
use serde_json::json;

const SECRET: &str = "Kd8#mZ2!vQ7@xR4&pW9@jL5^nT3*yF7=hG2+Ab1";

#[actix_web::test]
async fn json_checks_require_auth_and_bound_input_without_database_access() {
    let now = Utc::now();
    let claims = Claims {
        sub: "3f2504e0-4f89-41d3-9a0c-0305e82c3301".to_owned(),
        username: "alice".to_owned(),
        iat: now.timestamp(),
        exp: (now + Duration::hours(1)).timestamp(),
        iss: ISSUER.to_owned(),
        aud: AUDIENCE.to_owned(),
    };
    let token = encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(SECRET.as_bytes()),
    )
    .unwrap();
    let pool = sqlx::postgres::PgPoolOptions::new()
        .connect_lazy("postgres://nobody@127.0.0.1:1/nonexistent")
        .unwrap();
    let config = markdown_cloud_editor::Config::new(
        "postgres://nobody@127.0.0.1:1/nonexistent".to_owned(),
        SECRET.to_owned(),
        "127.0.0.1:8080".to_owned(),
        3600,
    )
    .unwrap();
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(AppState::new(pool)))
            .app_data(web::Data::new(config))
            .configure(markdown_cloud_editor::configure_app),
    )
    .await;

    let request = test::TestRequest::post()
        .uri("/api/v1/checks/json")
        .set_json(json!({"blocks": ["{}"]}))
        .to_request();
    assert_eq!(
        test::call_service(&app, request).await.status(),
        StatusCode::UNAUTHORIZED
    );

    let request = test::TestRequest::post()
        .uri("/api/v1/checks/json")
        .insert_header((header::AUTHORIZATION, format!("Bearer {token}")))
        .set_json(json!({"blocks": ["{\"标题\":1}", "{\"😀\":1,}", "[1,2]"]}))
        .to_request();
    let response = test::call_service(&app, request).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: serde_json::Value = test::read_body_json(response).await;
    assert_eq!(body["results"][0]["valid"], true);
    assert_eq!(body["results"][1]["valid"], false);
    assert!(body["results"][1]["message"].as_str().is_some());
    assert_eq!(body["results"][1]["fix_offset"], 7);
    assert_eq!(body["results"][2]["valid"], true);

    let source = "前😀\r\n```json\r\n{\"😀\":1,}\r\n```\r\n\r\n$x^2$";
    let request = test::TestRequest::post()
        .uri("/api/v1/checks/document")
        .set_json(json!({"content": source}))
        .to_request();
    assert_eq!(
        test::call_service(&app, request).await.status(),
        StatusCode::UNAUTHORIZED
    );
    let request = test::TestRequest::post()
        .uri("/api/v1/checks/document")
        .insert_header((header::AUTHORIZATION, format!("Bearer {token}")))
        .set_json(json!({"content": source}))
        .to_request();
    let response = test::call_service(&app, request).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: serde_json::Value = test::read_body_json(response).await;
    assert_eq!(body["checked_json"], 1);
    assert_eq!(body["checked_math"], 1);
    assert_eq!(body["diagnostics"][0]["rule"], "json.syntax");
    assert_eq!(body["diagnostics"][0]["line"], 3);
    assert_eq!(body["diagnostics"][0]["fix"]["expected"], ",");
    let comma = source.find(",}").unwrap();
    assert_eq!(
        body["diagnostics"][0]["fix"]["start"],
        source[..comma].encode_utf16().count()
    );

    let request = test::TestRequest::post()
        .uri("/api/v1/checks/document")
        .insert_header((header::AUTHORIZATION, format!("Bearer {token}")))
        .set_json(json!({"content": "中".repeat(90_000)}))
        .to_request();
    assert_eq!(
        test::call_service(&app, request).await.status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );

    for (blocks, expected) in [
        (vec![String::new(); 1001], StatusCode::BAD_REQUEST),
        (vec!["中".repeat(90_000)], StatusCode::PAYLOAD_TOO_LARGE),
    ] {
        let request = test::TestRequest::post()
            .uri("/api/v1/checks/json")
            .insert_header((header::AUTHORIZATION, format!("Bearer {token}")))
            .set_json(json!({"blocks": blocks}))
            .to_request();
        assert_eq!(test::call_service(&app, request).await.status(), expected);
    }
}
