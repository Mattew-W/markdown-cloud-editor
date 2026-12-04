//! 静态资源与应用 API 的集成行为。

use actix_web::{App, http::StatusCode, http::header, test};
use markdown_cloud_editor::configure_app;

#[actix_web::test]
async fn app_serves_public_resources_and_hides_private_files() {
    let app = test::init_service(App::new().configure(configure_app)).await;
    let public_files = [
        ("/", "text/html"),
        ("/index.html", "text/html"),
        ("/css/style.css", "text/css"),
        ("/js/api.js", "javascript"),
        ("/js/app.js", "javascript"),
        ("/js/drafts.js", "javascript"),
        ("/js/document-check.js", "javascript"),
        ("/js/editor.js", "javascript"),
        ("/js/sync.js", "javascript"),
        ("/vendor/dompurify/purify.min.js", "javascript"),
        ("/vendor/marked/marked.min.js", "javascript"),
        ("/vendor/katex/katex.min.js", "javascript"),
        ("/vendor/katex/katex.min.css", "text/css"),
        ("/vendor/marked-katex-extension/index.umd.js", "javascript"),
        ("/vendor/katex/fonts/KaTeX_Main-Regular.woff2", "font/woff2"),
        ("/vendor/katex/fonts/KaTeX_Main-Regular.woff", "font/woff"),
        ("/vendor/katex/fonts/KaTeX_Main-Regular.ttf", "font/ttf"),
    ];
    for (path, mime) in public_files {
        let response =
            test::call_service(&app, test::TestRequest::get().uri(path).to_request()).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        let content_type = response
            .headers()
            .get(header::CONTENT_TYPE)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(content_type.contains(mime), "{path}: {content_type}");
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "no-store"
        );
        assert!(!test::read_body(response).await.is_empty(), "{path}");

        let response = test::call_service(
            &app,
            test::TestRequest::default()
                .method(actix_web::http::Method::HEAD)
                .uri(path)
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "HEAD {path}");
        assert!(
            response
                .headers()
                .get(header::CONTENT_TYPE)
                .unwrap()
                .to_str()
                .unwrap()
                .contains(mime)
        );
    }

    for path in [
        "/.env",
        "/package.json",
        "/package-lock.json",
        "/js/tests/app.test.js",
        "/js/README.md",
        "/run_tests.mjs",
        "/vendor/katex/fonts/KaTeX_..%2f..%2fpackage.json",
        "/vendor/katex/fonts/KaTeX_foo%5c..%5cpackage.woff",
        "/vendor/katex/fonts/KaTeX_Main-Regular.woff2%00",
        "/vendor/katex/fonts/KaTeX_Main-Regular.woff2/../../package.json",
        "/%2e%2e/.env",
    ] {
        let response =
            test::call_service(&app, test::TestRequest::get().uri(path).to_request()).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
    }

    let response = test::call_service(
        &app,
        test::TestRequest::post().uri("/index.html").to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
    let response = test::call_service(
        &app,
        test::TestRequest::get()
            .uri("/api/v1/no-such-route")
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body: serde_json::Value = test::read_body_json(response).await;
    assert_eq!(body["error"]["code"], "NOT_FOUND");
}

#[actix_web::test]
async fn every_katex_font_referenced_by_the_stylesheet_is_served() {
    let app = test::init_service(App::new().configure(configure_app)).await;
    let stylesheet = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/frontend/vendor/katex/katex.min.css"
    ))
    .unwrap();
    let mut count = 0;
    for part in stylesheet.split("url(fonts/").skip(1) {
        let filename = part.split(')').next().unwrap();
        let path = format!("/vendor/katex/fonts/{filename}");
        let response =
            test::call_service(&app, test::TestRequest::get().uri(&path).to_request()).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        count += 1;
    }
    assert!(count > 0);
}

#[actix_web::test]
async fn encoded_public_paths_work_without_allowing_encoded_traversal() {
    let app = test::init_service(App::new().configure(configure_app)).await;
    for (encoded, plain) in [
        ("/js/%61pp.js", "/js/app.js"),
        ("/js%2Fapp.js", "/js/app.js"),
        ("/index%2Ehtml", "/index.html"),
        (
            "/vendor/katex/fonts/KaTeX_%4dain-Regular.woff2",
            "/vendor/katex/fonts/KaTeX_Main-Regular.woff2",
        ),
    ] {
        let expected =
            test::call_service(&app, test::TestRequest::get().uri(plain).to_request()).await;
        let expected_body = test::read_body(expected).await;
        let response =
            test::call_service(&app, test::TestRequest::get().uri(encoded).to_request()).await;
        assert_eq!(response.status(), StatusCode::OK, "{encoded}");
        assert_eq!(test::read_body(response).await, expected_body, "{encoded}");
        let response = test::call_service(
            &app,
            test::TestRequest::default()
                .method(actix_web::http::Method::HEAD)
                .uri(encoded)
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK, "HEAD {encoded}");
    }
    for path in [
        "/%2e%2e/.env",
        "/js%2f..%2fpackage.json",
        "/vendor/katex/fonts/KaTeX_Main-Regular%2f..%2f..%2fpackage.json",
        "/%256as/app.js",
        "/js/%FFpp.js",
        "/api/v1/%6eo-such-route",
    ] {
        let response =
            test::call_service(&app, test::TestRequest::get().uri(path).to_request()).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
        let body: serde_json::Value = test::read_body_json(response).await;
        assert_eq!(body["error"]["code"], "NOT_FOUND", "{path}");
    }
}
