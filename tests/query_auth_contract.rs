use actix_web::{
    App, HttpMessage,
    http::{StatusCode, header},
    test, web,
};
use chrono::{Duration, Utc};
use jsonwebtoken::{EncodingKey, Header, encode};
use markdown_cloud_editor::{
    auth::token::{AUDIENCE, Claims, ISSUER},
    middleware::RequestIdLayer,
    routes::auth::AuthConfig,
    state::AppState,
};

const SECRET: &str = "Kd8#mZ2!vQ7@xR4&pW9@jL5^nT3*yF7=hG2+Ab1";

fn token() -> String {
    let now = Utc::now();
    let claims = Claims {
        sub: "3f2504e0-4f89-41d3-9a0c-0305e82c3301".to_owned(),
        username: "alice".to_owned(),
        iat: now.timestamp(),
        exp: (now + Duration::hours(1)).timestamp(),
        iss: ISSUER.to_owned(),
        aud: AUDIENCE.to_owned(),
    };
    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(SECRET.as_bytes()),
    )
    .unwrap()
}

#[actix_web::test]
async fn invalid_queries_and_oversized_auth_bodies_use_error_contract() {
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
            .app_data(web::Data::new(AuthConfig::default()))
            .wrap(RequestIdLayer)
            .configure(markdown_cloud_editor::configure_app),
    )
    .await;

    let bearer = format!("Bearer {}", token());
    let queries = [
        test::TestRequest::get()
            .uri("/api/v1/documents?limit=not-a-number")
            .insert_header((header::AUTHORIZATION, bearer.clone()))
            .to_request(),
        test::TestRequest::delete()
            .uri("/api/v1/documents/3f2504e0-4f89-41d3-9a0c-0305e82c3301")
            .insert_header((header::AUTHORIZATION, bearer))
            .to_request(),
    ];
    for req in queries {
        let resp = test::call_service(&app, req).await;
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
        assert!(
            resp.headers()
                .get(header::CONTENT_TYPE)
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("application/json")
        );
        let request_id = resp
            .headers()
            .get("x-request-id")
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        let body: serde_json::Value = test::read_body_json(resp).await;
        assert_eq!(body["error"]["code"], "BAD_REQUEST");
        assert_eq!(body["error"]["request_id"], request_id);
    }
    for path in ["/api/v1/auth/register", "/api/v1/auth/login"] {
        for known_length in [true, false] {
            let payload = "x".repeat(4097);
            let mut req = test::TestRequest::post()
                .uri(path)
                .insert_header((header::CONTENT_TYPE, "application/json"));
            if known_length {
                req = req.insert_header((header::CONTENT_LENGTH, payload.len().to_string()));
            }
            let mut req = req.set_payload(payload).to_request();
            if !known_length {
                req.headers_mut().remove(header::CONTENT_LENGTH);
            }
            assert_eq!(
                req.headers().contains_key(header::CONTENT_LENGTH),
                known_length
            );
            let resp = test::call_service(&app, req).await;
            assert_eq!(
                resp.status(),
                StatusCode::PAYLOAD_TOO_LARGE,
                "{path}, known_length={known_length}"
            );
            assert!(
                resp.headers()
                    .get(header::CONTENT_TYPE)
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .starts_with("application/json")
            );
            let request_id = resp
                .headers()
                .get("x-request-id")
                .unwrap()
                .to_str()
                .unwrap()
                .to_owned();
            let body: serde_json::Value = test::read_body_json(resp).await;
            assert_eq!(body["error"]["code"], "PAYLOAD_TOO_LARGE");
            assert_eq!(body["error"]["request_id"], request_id);
        }
    }
}
