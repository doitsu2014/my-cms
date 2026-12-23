//! The write rule for article bodies, through the real `/posts` routes on PostgreSQL, and the
//! two GraphQL schemas.

use std::sync::Arc;

use async_graphql::dynamic::Schema;
use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
    Extension, Router,
};
use domain_interface::{AuthenticatedActor, DomainContext};
use domain_posts::domain::graphql::contribute_post_schema;
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, FromQueryResult, Statement};
use serde_json::{json, Value};
use test_helpers::{setup_test_space, ContainerAsyncPostgresEx};
use tower::ServiceExt;
use uuid::Uuid;

const FORMAT_REFUSAL: &str =
    "contentFormat: New or changed content must be Markdown. Send contentFormat \"markdown\".";
const POST_HTML: &str = "<p>One</p>\r\n<h2 class=\"x\">Hai</h2>  \n";
const TRANSLATION_HTML: &str = "<p>Một</p>\r\n\t<p>Hai</p>";
const TRICKY_MARKDOWN: &str =
    "# Tiếng Việt  \r\n\r\n\tcode\n\n`$`` $& $$ <span title=\"x\">giữ nguyên</span>  \n\n";

struct Cms {
    conn: DatabaseConnection,
    app: Router,
    category_id: Uuid,
}

/// Everything a save may change in a body, plus the row's identity.
#[derive(Debug, Clone, PartialEq, FromQueryResult)]
struct StoredRow {
    id: Uuid,
    language_code: String,
    title: String,
    content: String,
    content_format: String,
    original_html: Option<String>,
}

impl Cms {
    async fn start() -> Self {
        let space = setup_test_space().await;
        let conn = space.postgres.get_database_connection().await;
        space.keep_until_exit();
        let category_id = Uuid::new_v4();
        execute(
            &conn,
            "INSERT INTO categories (id, display_name, slug, category_type, created_by, created_at, row_version)
             VALUES ($1, 'Cat', 'cat', 'Blog', 'test', now(), 1)",
            vec![category_id.into()],
        )
        .await;
        let ctx = DomainContext {
            conn: Arc::new(conn.clone()),
            graphql_immutable: Arc::new(schema(&conn, false)),
            graphql_mutable: Arc::new(schema(&conn, true)),
        };
        let actor = AuthenticatedActor {
            user_id: "u1".into(),
            email: Some("author@example.com".into()),
            primary_role: "authenticated".into(),
            app_roles: vec![],
        };
        let app = domain_posts::api::routes(&ctx)
            .into_iter()
            .fold(Router::new(), |app, r| app.merge(r.router))
            .layer(Extension(actor))
            .with_state(ctx);
        Self {
            conn,
            app,
            category_id,
        }
    }

    /// An article from before the migration: the format column gets its default.
    async fn seed_html_post(&self) -> Uuid {
        let id = Uuid::new_v4();
        execute(
            &self.conn,
            "INSERT INTO posts (id, title, preview_content, content, thumbnail_paths, slug, published, created_by, created_at, category_id, row_version)
             VALUES ($1, 'Old', 'Short', $2, '{}', $3, false, 'test', now(), $4, 1)",
            vec![id.into(), POST_HTML.into(), format!("old-{id}").into(), self.category_id.into()],
        )
        .await;
        id
    }

    async fn seed_translation(&self, post_id: Uuid, language: &str) -> Uuid {
        let id = Uuid::new_v4();
        execute(
            &self.conn,
            "INSERT INTO post_translations (id, post_id, language_code, title, slug, preview_content, content)
             VALUES ($1, $2, $3, 'Cu', $4, '', $5)",
            vec![id.into(), post_id.into(), language.into(), format!("cu-{id}").into(), TRANSLATION_HTML.into()],
        )
        .await;
        id
    }

    async fn send(&self, method: &str, uri: &str, body: &Value) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    async fn get(&self, id: Uuid) -> Value {
        let (status, body) = self
            .send("GET", &format!("/posts/{id}"), &Value::Null)
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body["data"].clone()
    }

    async fn put_ok(&self, body: &Value) {
        let (status, response) = self.send("PUT", "/posts", body).await;
        assert_eq!(status, StatusCode::OK, "{response}");
    }

    /// Sends a `PUT` that must fail with `message` and leave every table as it was.
    async fn put_refused(&self, case: &str, body: &Value, message: &str) {
        let before = self.snapshot().await;
        let (status, response) = self.send("PUT", "/posts", body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{case}: {response}");
        let error = response["errors"][0].as_str().unwrap();
        assert!(error.contains(message), "{case}: {error}");
        assert_eq!(self.snapshot().await, before, "{case}");
    }

    /// Every row of every table a post save can touch.
    async fn snapshot(&self) -> Vec<String> {
        let mut rows = vec![];
        for table in ["posts", "post_translations", "tags", "post_tags"] {
            let query = format!("SELECT t::text AS row FROM {table} t ORDER BY 1");
            let found = self
                .conn
                .query_all(Statement::from_string(DbBackend::Postgres, query))
                .await
                .unwrap();
            rows.extend(
                found
                    .iter()
                    .map(|r| r.try_get::<String>("", "row").unwrap()),
            );
        }
        rows
    }

    async fn post_row(&self, id: Uuid) -> StoredRow {
        self.rows("SELECT id, '' AS language_code, title, content, content_format, original_html FROM posts WHERE id = $1", id)
            .await
            .remove(0)
    }

    async fn translation_rows(&self, post_id: Uuid) -> Vec<StoredRow> {
        self.rows("SELECT id, language_code, title, content, content_format, original_html FROM post_translations WHERE post_id = $1 ORDER BY id", post_id)
            .await
    }

    async fn rows(&self, query: &str, id: Uuid) -> Vec<StoredRow> {
        StoredRow::find_by_statement(Statement::from_sql_and_values(
            DbBackend::Postgres,
            query,
            [id.into()],
        ))
        .all(&self.conn)
        .await
        .unwrap()
    }
}

fn schema(conn: &DatabaseConnection, with_mutations: bool) -> Schema {
    contribute_post_schema(conn.clone(), None, None, with_mutations).unwrap()
}

async fn execute(conn: &DatabaseConnection, sql: &str, values: Vec<sea_orm::Value>) {
    conn.execute(Statement::from_sql_and_values(
        DbBackend::Postgres,
        sql,
        values,
    ))
    .await
    .unwrap();
}

/// What the admin sends for a loaded post: every body with its format, tags left alone.
fn put_body(post: &Value) -> Value {
    let translations: Vec<Value> = post["translations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            json!({
                "id": t["id"], "title": t["title"], "languageCode": t["languageCode"],
                "previewContent": t["previewContent"], "content": t["content"],
                "contentFormat": t["contentFormat"]
            })
        })
        .collect();
    json!({
        "id": post["id"], "title": post["title"], "previewContent": post["previewContent"],
        "content": post["content"], "contentFormat": post["contentFormat"],
        "published": post["published"], "categoryId": post["categoryId"],
        "rowVersion": post["rowVersion"], "tagNames": post["tagNames"],
        "thumbnailPaths": post["thumbnailPaths"], "translations": translations
    })
}

fn translation_item(language: &str, content: &str) -> Value {
    json!({"title": "Moi", "languageCode": language, "previewContent": "", "content": content, "contentFormat": "markdown"})
}

#[tokio::test]
async fn markdown_round_trips_byte_for_byte_through_post_and_put() {
    let cms = Cms::start().await;
    let mut create = json!({
        "title": "New", "content": TRICKY_MARKDOWN, "contentFormat": "markdown",
        "published": false, "thumbnailPaths": [], "categoryId": cms.category_id,
        "translations": [translation_item("vi", TRICKY_MARKDOWN)]
    });
    let (status, created) = cms.send("POST", "/posts", &create).await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id: Uuid = created["data"].as_str().unwrap().parse().unwrap();

    let edited = format!("{TRICKY_MARKDOWN}- [ ] thêm\t \n");
    for expected in [TRICKY_MARKDOWN, edited.as_str()] {
        let post = cms.get(id).await;
        for body in [&post, &post["translations"][0]] {
            assert_eq!(body["content"], expected);
            assert_eq!(body["contentFormat"], "markdown");
        }
        let mut next = put_body(&post);
        next["content"] = json!(edited);
        next["translations"][0]["content"] = json!(edited);
        cms.put_ok(&next).await;
    }
    assert_eq!(cms.post_row(id).await.original_html, None);

    // The same body without a declared format, or as html, creates nothing.
    let before = cms.snapshot().await;
    create["title"] = json!("Another");
    for (field, value) in [
        ("post", Value::Null),
        ("post", json!("html")),
        ("translation", Value::Null),
        ("translation", json!("html")),
    ] {
        let mut request = create.clone();
        match field {
            "post" => request["contentFormat"] = value,
            _ => request["translations"][0]["contentFormat"] = value,
        }
        let (status, response) = cms.send("POST", "/posts", &request).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{field}: {response}");
        assert_eq!(response["errors"][0], FORMAT_REFUSAL);
    }
    assert_eq!(cms.snapshot().await, before);
}

#[tokio::test]
async fn put_refuses_changed_bodies_not_declared_as_markdown() {
    let cms = Cms::start().await;
    let id = cms.seed_html_post().await;
    cms.seed_translation(id, "vi").await;
    let loaded = put_body(&cms.get(id).await);
    let changed = "<p>changed</p>";

    for format in [Value::Null, json!("html")] {
        let mut post_body = loaded.clone();
        post_body["content"] = json!(changed);
        post_body["contentFormat"] = format.clone();
        cms.put_refused("post", &post_body, FORMAT_REFUSAL).await;

        let mut with_id = loaded.clone();
        with_id["translations"][0]["content"] = json!(changed);
        with_id["translations"][0]["contentFormat"] = format.clone();
        cms.put_refused("translation", &with_id, FORMAT_REFUSAL)
            .await;

        let mut without_id = with_id.clone();
        without_id["translations"][0]["id"] = Value::Null;
        cms.put_refused("translation without id", &without_id, FORMAT_REFUSAL)
            .await;

        let mut new_language = loaded.clone();
        let mut item = translation_item("de", changed);
        item["contentFormat"] = format;
        new_language["translations"]
            .as_array_mut()
            .unwrap()
            .push(item);
        cms.put_refused("new language", &new_language, FORMAT_REFUSAL)
            .await;
    }
}

#[tokio::test]
async fn put_refuses_a_translation_id_from_another_post() {
    let cms = Cms::start().await;
    let id = cms.seed_html_post().await;
    let other_post = cms.seed_html_post().await;
    let foreign = cms.seed_translation(other_post, "vi").await;
    let mut body = put_body(&cms.get(id).await);
    let mut item = translation_item("vi", "# mine now");
    item["id"] = json!(foreign);
    body["translations"] = json!([item]);
    cms.put_refused("foreign id", &body, "does not belong to this post")
        .await;
}

#[tokio::test]
async fn put_refuses_two_translations_that_save_to_one_row() {
    let cms = Cms::start().await;
    let id = cms.seed_html_post().await;
    let vi = cms.seed_translation(id, "vi").await;
    let mut body = put_body(&cms.get(id).await);
    let mut by_id = translation_item("vi", "# c");
    by_id["id"] = json!(vi);
    let pairs = [
        (
            "same stored language",
            [translation_item("vi", "# a"), translation_item("VI", "# b")],
        ),
        ("same id", [by_id.clone(), by_id]),
        // The row does not exist yet, but both items name the same one.
        (
            "same new language",
            [translation_item("de", "# a"), translation_item("DE", "# b")],
        ),
    ];
    for (case, pair) in pairs {
        body["translations"] = json!(pair);
        cms.put_refused(case, &body, "would save to the same row")
            .await;
    }
}

#[tokio::test]
async fn put_saves_two_stored_rows_of_one_language_sent_with_their_ids() {
    let cms = Cms::start().await;
    let id = cms.seed_html_post().await;
    let mut ids = [
        cms.seed_translation(id, "vi").await,
        cms.seed_translation(id, "VI").await,
    ];
    ids.sort();
    let mut body = put_body(&cms.get(id).await);
    for item in body["translations"].as_array_mut().unwrap() {
        item["content"] = json!(format!("# {}", item["id"]));
        item["contentFormat"] = json!("markdown");
    }
    cms.put_ok(&body).await;
    let rows = cms.translation_rows(id).await;
    assert_eq!(rows.iter().map(|r| r.id).collect::<Vec<_>>(), ids);
    for row in rows {
        assert_eq!(row.content, format!("# \"{}\"", row.id));
        assert_eq!(row.original_html.as_deref(), Some(TRANSLATION_HTML));
    }
}

#[tokio::test]
async fn put_keeps_unedited_bodies_whatever_else_changes() {
    let cms = Cms::start().await;
    let id = cms.seed_html_post().await;
    cms.seed_translation(id, "vi").await;
    let post_before = cms.post_row(id).await;
    let translations_before = cms.translation_rows(id).await;

    let mut body = put_body(&cms.get(id).await);
    body["title"] = json!("Renamed");
    body["translations"][0]["title"] = json!("Doi ten");
    cms.put_ok(&body).await;
    // The admin before this change sends no format; other fields must still save.
    let mut old_client = put_body(&cms.get(id).await);
    old_client["title"] = json!("Renamed again");
    old_client.as_object_mut().unwrap().remove("contentFormat");
    old_client["translations"][0]
        .as_object_mut()
        .unwrap()
        .remove("contentFormat");
    cms.put_ok(&old_client).await;

    let post = cms.post_row(id).await;
    assert_eq!(post.title, "Renamed again");
    assert_eq!(
        StoredRow {
            title: post_before.title.clone(),
            ..post
        },
        post_before
    );
    let translation = cms.translation_rows(id).await.remove(0);
    assert_eq!(translation.title, "Doi ten");
    assert_eq!(
        StoredRow {
            title: translations_before[0].title.clone(),
            ..translation
        },
        translations_before[0]
    );
}

#[tokio::test]
async fn unedited_markdown_with_crlf_keeps_its_bytes() {
    let cms = Cms::start().await;
    let id = cms.seed_html_post().await;
    let mut body = put_body(&cms.get(id).await);
    body["content"] = json!("# a\r\n\r\nb\r\n");
    body["contentFormat"] = json!("markdown");
    cms.put_ok(&body).await;
    let saved = cms.post_row(id).await;
    cms.put_ok(&put_body(&cms.get(id).await)).await;
    assert_eq!(cms.post_row(id).await, saved);
    assert_eq!(saved.content, "# a\r\n\r\nb\r\n");
}

#[tokio::test]
async fn first_markdown_save_backs_up_the_html_and_later_saves_keep_it() {
    let cms = Cms::start().await;
    let id = cms.seed_html_post().await;
    let translation_id = cms.seed_translation(id, "vi").await;
    // Second and third save: no translation id, and the language in other letter case.
    for (content, language, send_id) in [
        ("# first", "vi", true),
        ("# second", "vi", false),
        ("# third", "VI", false),
    ] {
        let mut body = put_body(&cms.get(id).await);
        body["content"] = json!(content);
        body["contentFormat"] = json!("markdown");
        let mut item = translation_item(language, content);
        if send_id {
            item["id"] = json!(translation_id);
        }
        body["translations"] = json!([item]);
        cms.put_ok(&body).await;

        let post = cms.post_row(id).await;
        assert_eq!(post.content, content);
        assert_eq!(post.content_format, "markdown");
        assert_eq!(post.original_html.as_deref(), Some(POST_HTML));
        let translations = cms.translation_rows(id).await;
        assert_eq!(translations.len(), 1);
        assert_eq!(translations[0].id, translation_id);
        assert_eq!(translations[0].language_code, "vi");
        assert_eq!(translations[0].content, content);
        assert_eq!(translations[0].content_format, "markdown");
        assert_eq!(
            translations[0].original_html.as_deref(),
            Some(TRANSLATION_HTML)
        );
    }

    let rest = cms.get(id).await.to_string();
    assert!(
        !rest.contains("originalHtml") && !rest.contains("<p>"),
        "{rest}"
    );
    let query = format!(
        r#"{{ posts(filters: {{ id: {{ eq: "{id}" }} }}) {{ nodes {{ content contentFormat postTranslations {{ nodes {{ content contentFormat }} }} }} }} }}"#
    );
    let (_, public) = cms
        .send("POST", "/posts/graphql/immutable", &json!({"query": query}))
        .await;
    let markdown = json!({"content": "# third", "contentFormat": "markdown"});
    let mut expected = markdown.clone();
    expected["postTranslations"] = json!({"nodes": [markdown]});
    assert_eq!(public["data"]["posts"]["nodes"], json!([expected]));
}

#[tokio::test]
async fn first_markdown_save_without_a_translation_id_keeps_the_row_and_backs_it_up() {
    let cms = Cms::start().await;
    let id = cms.seed_html_post().await;
    let translation_id = cms.seed_translation(id, "vi").await;
    let mut body = put_body(&cms.get(id).await);
    body["translations"] = json!([
        translation_item("Vi", "# mới"),
        translation_item("de", "# neu")
    ]);
    cms.put_ok(&body).await;
    let rows = cms.translation_rows(id).await;
    assert_eq!(rows.len(), 2);
    let vi = rows.iter().find(|r| r.id == translation_id).unwrap();
    assert_eq!(
        (vi.language_code.as_str(), vi.content.as_str()),
        ("vi", "# mới")
    );
    assert_eq!(vi.original_html.as_deref(), Some(TRANSLATION_HTML));
}

#[tokio::test]
async fn stale_row_version_changes_nothing_and_is_reported_before_the_format() {
    let cms = Cms::start().await;
    let id = cms.seed_html_post().await;
    cms.seed_translation(id, "vi").await;
    let mut body = put_body(&cms.get(id).await);
    body["rowVersion"] = json!(7);
    body["content"] = json!("# changed");
    body["tagNames"] = json!(["brand-new"]);
    for format in ["markdown", "html"] {
        body["contentFormat"] = json!(format);
        cms.put_refused(format, &body, "Row version is not matched")
            .await;
    }
}

const INTROSPECTION: &str = "{ __schema {
    mutationType { fields { name } }
    types { name fields { name } inputFields { name } }
} }";

#[tokio::test]
async fn graphql_schemas_cannot_write_articles_and_hide_the_backup() {
    let cms = Cms::start().await;
    for (with_mutations, endpoint) in [(false, "immutable"), (true, "mutable")] {
        let uri = format!("/posts/graphql/{endpoint}");
        let (_, body) = cms
            .send("POST", &uri, &json!({"query": INTROSPECTION}))
            .await;
        let schema = &body["data"]["__schema"];
        assert!(!schema.to_string().contains("originalHtml"), "{endpoint}");
        for name in ["Posts", "PostTranslations"] {
            let types = schema["types"].as_array().unwrap();
            let fields = &types.iter().find(|t| t["name"] == name).unwrap()["fields"];
            assert!(fields.to_string().contains("\"contentFormat\""), "{name}");
        }
        let mutations: Vec<&str> = schema["mutationType"]["fields"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|f| f["name"].as_str())
            .collect();
        let on_articles = |name: &&&str| {
            ["posts", "postTranslations"]
                .iter()
                .any(|entity| name.starts_with(entity))
        };
        assert_eq!(mutations.iter().find(on_articles), None, "{mutations:?}");
        for kept in [
            "categoriesCreateOne",
            "categoriesUpdate",
            "tagsDelete",
            "postTagsCreateOne",
        ] {
            assert_eq!(
                mutations.contains(&kept),
                with_mutations,
                "{kept}: {mutations:?}"
            );
        }
    }
}

/// The fields `apps/ducth-dev-website/src/infrastructure/graphql/queries.ts` asks for.
#[tokio::test]
async fn public_graphql_answers_the_site_article_query() {
    let cms = Cms::start().await;
    let id = cms.seed_html_post().await;
    cms.seed_translation(id, "vi").await;
    let query = "query GetPostBySlug($slug: String!) {
        posts(filters: { slug: { eq: $slug } }) { nodes {
            id title previewContent thumbnailPaths slug content contentFormat published
            createdBy createdAt lastModifiedBy lastModifiedAt categoryId
            categories { displayName slug }
            rowVersion
            postTags { nodes { tags { id name slug } } }
            postTranslations { nodes {
                languageCode title previewContent content contentFormat
            } }
        } }
    }";
    let request = json!({"query": query, "variables": {"slug": format!("old-{id}")}});
    let (_, body) = cms.send("POST", "/posts/graphql/immutable", &request).await;
    assert!(body.get("errors").is_none(), "{body}");
    let post = &body["data"]["posts"]["nodes"][0];
    assert_eq!(post["content"], POST_HTML);
    assert_eq!(post["contentFormat"], "html");
    assert_eq!(post["categories"]["slug"], "cat");
    let translation = &post["postTranslations"]["nodes"][0];
    assert_eq!(translation["content"], TRANSLATION_HTML);
    assert_eq!(translation["contentFormat"], "html");
}
