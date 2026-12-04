//! 真实 PostgreSQL 中验证历史迁移、隔离、并发恢复与回滚。

use actix_web::{App, http::StatusCode, test, web};
use markdown_cloud_editor::{
    Config,
    auth::token::issue_token,
    configure_app,
    error::ErrorCode,
    repositories::{document_history_repo, document_repo},
    state::AppState,
};
use sqlx::postgres::PgPoolOptions;
use uuid::Uuid;

const SECRET: &str = "Kd8#mZ2!vQ7@xR4&pW9@jL5^nT3*yF7=hG2+Ab1";

#[actix_web::test]
#[ignore = "需要独立的真实 PostgreSQL 测试数据库"]
async fn history_migration_authorization_restore_and_rollback() {
    let url = std::env::var("TEST_DATABASE_URL").expect("必须设置 TEST_DATABASE_URL");
    let schema = format!("t_history_{}", Uuid::new_v4().simple());
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .after_connect({
            let schema = schema.clone();
            move |connection, _| {
                let sql = format!("SET search_path TO {schema}");
                Box::pin(async move {
                    sqlx::query(&sql).execute(connection).await?;
                    Ok(())
                })
            }
        })
        .connect(&url)
        .await
        .unwrap();
    sqlx::query(&format!("CREATE SCHEMA {schema}"))
        .execute(&pool)
        .await
        .unwrap();
    sqlx::raw_sql(include_str!("../migrations/0001_init.sql"))
        .execute(&pool)
        .await
        .unwrap();
    let owner = Uuid::new_v4();
    let other = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO users (id, username, password_hash) VALUES ($1, 'owner', 'hash'), ($2, 'other', 'hash')",
    )
    .bind(owner)
    .bind(other)
    .execute(&pool)
    .await
    .unwrap();

    // 旧库保持文档读写，尚未迁移的历史接口明确返回不可用。
    let legacy = document_repo::insert(&pool, owner, "旧标题", "旧正文")
        .await
        .unwrap();
    let unavailable = document_history_repo::list(&pool, legacy.id, owner, 20, 0)
        .await
        .unwrap_err();
    assert_eq!(unavailable.code(), ErrorCode::ServiceUnavailable);
    document_repo::update_atomic(&pool, legacy.id, owner, 1, "标题", "初始\n旧行\n")
        .await
        .unwrap();

    // 迁移回填当前版本，后续普通保存自动进入历史。
    sqlx::raw_sql(include_str!("../migrations/0002_document_history.sql"))
        .execute(&pool)
        .await
        .unwrap();
    let snapshot = document_history_repo::get(&pool, legacy.id, owner, 2)
        .await
        .unwrap();
    assert_eq!(snapshot.content, "初始\n旧行\n");
    document_repo::update_atomic(&pool, legacy.id, owner, 2, "标题", "初始\n新行\n")
        .await
        .unwrap();
    let new_doc = document_repo::insert(&pool, owner, "新文档", "新正文")
        .await
        .unwrap();
    assert_eq!(
        document_history_repo::get(&pool, new_doc.id, owner, 1)
            .await
            .unwrap()
            .content,
        "新正文"
    );

    let config = Config::new(url, SECRET.to_owned(), "127.0.0.1:8080".to_owned(), 3600).unwrap();
    let app = test::init_service(
        App::new()
            .app_data(web::Data::new(AppState::new(pool.clone())))
            .app_data(web::Data::new(config))
            .configure(configure_app),
    )
    .await;
    let token = issue_token(&owner.to_string(), "owner", SECRET, 3600)
        .unwrap()
        .0;
    let other_token = issue_token(&other.to_string(), "other", SECRET, 3600)
        .unwrap()
        .0;
    let history = format!("/api/v1/documents/{}/history", legacy.id);
    let response = test::call_service(
        &app,
        test::TestRequest::get()
            .uri(&history)
            .insert_header(("Authorization", format!("Bearer {token}")))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: serde_json::Value = test::read_body_json(response).await;
    assert_eq!(body["total"], 2);
    assert_eq!(body["versions"][0]["version"], 3);
    assert!(body["versions"][0].get("content").is_none());

    let response = test::call_service(
        &app,
        test::TestRequest::get()
            .uri(&format!("{history}/2"))
            .insert_header(("Authorization", format!("Bearer {token}")))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: serde_json::Value = test::read_body_json(response).await;
    assert_eq!(body["content"], "初始\n旧行\n");

    let diff = format!("{history}/2/diff");
    let response = test::call_service(
        &app,
        test::TestRequest::get()
            .uri(&diff)
            .insert_header(("Authorization", format!("Bearer {token}")))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: serde_json::Value = test::read_body_json(response).await;
    assert_eq!(body["from_version"], 2);
    assert_eq!(body["to_version"], 3);
    assert!(
        body["changes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["kind"] == "delete")
    );
    assert!(
        body["changes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["kind"] == "insert")
    );

    for uri in [history.clone(), format!("{history}/2"), diff] {
        let response = test::call_service(
            &app,
            test::TestRequest::get()
                .uri(&uri)
                .insert_header(("Authorization", format!("Bearer {other_token}")))
                .to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{uri}");
    }
    let operation = Uuid::new_v4();
    let restore_uri = format!("{history}/2/restore");
    let response = test::call_service(
        &app,
        test::TestRequest::post()
            .uri(&restore_uri)
            .insert_header(("Authorization", format!("Bearer {other_token}")))
            .set_json(serde_json::json!({"expected_version":3,"operation_id":operation}))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);

    // 同一操作 ID 的并发重试只能产生一个新版本。
    let first = actix_web::rt::spawn({
        let pool = pool.clone();
        async move { document_history_repo::restore(&pool, legacy.id, owner, 2, 3, operation).await }
    });
    let second = actix_web::rt::spawn({
        let pool = pool.clone();
        async move { document_history_repo::restore(&pool, legacy.id, owner, 2, 3, operation).await }
    });
    let one = first.await.unwrap().unwrap();
    let two = second.await.unwrap().unwrap();
    assert_eq!(one, two);
    assert_eq!(one.0, 4);
    assert_eq!(
        document_history_repo::restore(&pool, legacy.id, owner, 3, 3, operation)
            .await
            .unwrap_err()
            .code(),
        ErrorCode::BadRequest
    );
    assert_eq!(
        document_history_repo::restore(&pool, legacy.id, owner, 2, 3, Uuid::new_v4())
            .await
            .unwrap_err()
            .code(),
        ErrorCode::VersionConflict
    );
    let response = test::call_service(
        &app,
        test::TestRequest::post()
            .uri(&restore_uri)
            .insert_header(("Authorization", format!("Bearer {token}")))
            .set_json(serde_json::json!({"expected_version":3,"operation_id":operation}))
            .to_request(),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: serde_json::Value = test::read_body_json(response).await;
    assert_eq!(body["version"], 4);

    // 恢复操作表写入失败时，文档更新与历史快照同时回滚。
    sqlx::query("ALTER TABLE document_restore_operations ADD CONSTRAINT reject_test CHECK (result_version < 5)")
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        document_history_repo::restore(&pool, legacy.id, owner, 3, 4, Uuid::new_v4())
            .await
            .is_err()
    );
    let doc = document_repo::find_by_id_and_owner(&pool, legacy.id, owner)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(doc.version, 4);
    assert_eq!(doc.content, "初始\n旧行\n");
    assert!(
        document_history_repo::get(&pool, legacy.id, owner, 5)
            .await
            .is_err()
    );

    document_repo::delete_atomic(&pool, legacy.id, owner, 4)
        .await
        .unwrap();
    let remaining: (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM document_history WHERE document_id = $1")
            .bind(legacy.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(remaining.0, 0);
    sqlx::query(&format!("DROP SCHEMA {schema} CASCADE"))
        .execute(&pool)
        .await
        .unwrap();
}
