use domain_interface::{AuthenticatedActor, DomainContext};
use domain_posts::commands::{
    create_standalone_tag, rename_standalone_tag, save_post_translation, AppError,
    CategoryCreateHandler, CategoryCreateHandlerTrait, CategoryModifyHandler,
    CategoryModifyHandlerTrait, CategoryReadHandler, CategoryReadHandlerTrait,
    CreateCategoryRequest, CreatePostRequest, ModifyCategoryRequest, ModifyPostRequest,
    PostCreateHandler, PostCreateHandlerTrait, PostModifyHandler, PostModifyHandlerTrait,
    PostReadHandler, PostReadHandlerTrait, SavePostTranslationRequest,
};
use serde_json::{json, Value};
use uuid::Uuid;

const LIST_DEFAULT: usize = 20;
const LIST_MAX: usize = 100;
/// Fields `edit_post` advertises; anything else the caller sends is dropped.
const EDIT_POST_FIELDS: &[&str] = &[
    "id",
    "title",
    "content",
    "previewContent",
    "categoryId",
    "published",
    "tagNames",
    "thumbnailPaths",
    "rowVersion",
];

pub fn catalog() -> Vec<Value> {
    let id = json!({"type": "string", "format": "uuid"});
    let tags = json!({"type": "array", "items": {"type": "string"}});
    let category_type = json!({"type": "string", "enum": ["Blog", "Other"]});
    let row_version = json!({"type": "integer", "description": "Optional optimistic-concurrency check; defaults to the current version"});
    vec![
        tool("list_posts", "List posts, newest first (bounded page: limit default 20, max 100). Returns summaries without content.", json!({
            "type": "object",
            "properties": {
                "published": {"type": "boolean"},
                "limit": {"type": "integer", "minimum": 1, "maximum": LIST_MAX},
                "offset": {"type": "integer", "minimum": 0}
            }
        }), read_only()),
        tool("get_post", "Read one post by id: full content, tags, category, publish state, every translation and availableLanguages. Pass language to get only that translation (no source body); pass includeContent=false to omit content bodies (the result then has contentOmitted: true). Use rowVersion from this result when calling edit_post.", obj(json!({"id": id, "language": {"type": "string"}, "includeContent": {"type": "boolean", "default": true}}), &["id"]), read_only()),
        tool("list_categories", "List categories (use an id as categoryId for create_post)", json!({"type": "object", "properties": {}}), read_only()),
        tool("create_post", "Create a post", obj(json!({
            "title": {"type": "string"},
            "content": {"type": "string"},
            "previewContent": {"type": "string"},
            "categoryId": id,
            "published": {"type": "boolean", "default": false},
            "tagNames": tags,
            "thumbnailPaths": {"type": "array", "items": {"type": "string"}, "default": []}
        }), &["title", "content", "categoryId"]), write(false, false)),
        tool("edit_post", "Edit a post's source-language fields; only the fields given change. content replaces the whole body: read it with get_post, revise, and send the full text. Pass rowVersion from get_post so a concurrent edit is rejected instead of overwritten. Translations are not edited here; use save_post_translation.", obj(json!({
            "id": id,
            "title": {"type": "string"},
            "content": {"type": "string"},
            "previewContent": {"type": "string"},
            "categoryId": id,
            "published": {"type": "boolean"},
            "tagNames": tags,
            "thumbnailPaths": {"type": "array", "items": {"type": "string"}},
            "rowVersion": row_version
        }), &["id"]), write(true, true)),
        tool("publish_post", "Publish a post", obj(json!({"id": id, "rowVersion": row_version}), &["id"]), write(false, true)),
        tool("create_category", "Create a category", obj(json!({
            "displayName": {"type": "string"},
            "categoryType": category_type,
            "parentId": id,
            "tagNames": tags
        }), &["displayName", "categoryType"]), write(false, false)),
        tool("edit_category", "Edit a category; only the fields given change", obj(json!({
            "id": id,
            "displayName": {"type": "string"},
            "categoryType": category_type,
            "parentId": id,
            "tagNames": tags,
            "rowVersion": row_version
        }), &["id"]), write(true, true)),
        tool("create_tag", "Standalone tag create (trim + case-insensitive unique)", obj(json!({"name": {"type": "string"}}), &["name"]), write(false, false)),
        tool("rename_tag", "Standalone tag rename", obj(json!({"id": id, "name": {"type": "string"}}), &["id", "name"]), write(true, true)),
        tool("assign_tags_to_post", "Replace a post's tags (transactional with update)", obj(json!({"id": id, "tagNames": tags}), &["id", "tagNames"]), write(true, true)),
        tool("assign_tags_to_category", "Replace a category's tags", obj(json!({"id": id, "tagNames": tags}), &["id", "tagNames"]), write(true, true)),
        tool("save_post_translation", "Save a translation of a post that you produced (read the source with get_post {id}). Creates the language or replaces the existing one. The server checks paragraph coverage and HTML structure against the source.", obj(json!({"id": id, "language": {"type": "string", "pattern": "^[A-Za-z]{2,3}(-[A-Za-z0-9]{2,8})*$"}, "title": {"type": "string"}, "previewContent": {"type": "string"}, "content": {"type": "string"}}), &["id", "language", "title", "content"]), write(true, true)),
    ]
}

fn obj(properties: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": properties, "required": required})
}

fn tool(name: &str, description: &str, input_schema: Value, annotations: Value) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": input_schema,
        "annotations": annotations
    })
}

fn read_only() -> Value {
    json!({"readOnlyHint": true})
}

/// Write-tool hints. `idempotent` means repeating the same call leaves the same end state;
/// `edit_post` without `rowVersion` is last-writer-wins but still idempotent in effect.
fn write(destructive: bool, idempotent: bool) -> Value {
    json!({
        "readOnlyHint": false,
        "destructiveHint": destructive,
        "idempotentHint": idempotent
    })
}

pub async fn call(
    ctx: &DomainContext,
    actor: &AuthenticatedActor,
    name: &str,
    args: Value,
    allow_mutations: bool,
) -> Value {
    let mutating = !matches!(name, "list_posts" | "get_post" | "list_categories");
    if mutating && !allow_mutations {
        return err(
            "MUTATIONS_FAIL_CLOSED",
            "remote mutations are fail-closed until human security review",
        );
    }
    match name {
        "list_posts" => list_posts(ctx, &args).await,
        "get_post" => get_post(ctx, &args).await,
        "list_categories" => list_categories(ctx).await,
        "create_post" => mutate_create_post(ctx, actor, args).await,
        "edit_post" | "assign_tags_to_post" => mutate_edit_post(ctx, actor, args).await,
        "publish_post" => mutate_publish(ctx, actor, args).await,
        "create_category" => mutate_create_category(ctx, actor, args).await,
        "edit_category" | "assign_tags_to_category" => mutate_edit_category(ctx, actor, args).await,
        "create_tag" => mutate_create_tag(ctx, actor, args).await,
        "rename_tag" => mutate_rename_tag(ctx, actor, args).await,
        "save_post_translation" => mutate_save_translation(ctx, actor, args).await,
        other => err("UNKNOWN_TOOL", &format!("unknown tool {other}")),
    }
}

// ponytail: loads every post then pages in memory; push limit/offset into SQL if post count grows large.
async fn list_posts(ctx: &DomainContext, args: &Value) -> Value {
    let published = args.get("published").and_then(Value::as_bool);
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .map_or(LIST_DEFAULT, |n| n as usize)
        .clamp(1, LIST_MAX);
    let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let handler = PostReadHandler {
        db: ctx.conn.clone(),
    };
    let mut posts = match handler
        .handle_get_posts_with_filtering(None, published)
        .await
    {
        Ok(p) => p,
        Err(e) => return app_err(e),
    };
    posts.sort_by_key(|p| std::cmp::Reverse(p.created_at));
    let total = posts.len();
    let page: Vec<Value> = posts
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|p| {
            json!({
                "id": p.id, "title": p.title, "slug": p.slug, "published": p.published,
                "categoryId": p.category_id, "tagNames": p.tag_names, "rowVersion": p.row_version,
                "createdAt": p.created_at, "lastModifiedAt": p.last_modified_at
            })
        })
        .collect();
    ok(&json!({"total": total, "offset": offset, "limit": limit, "posts": page}).to_string())
}

async fn list_categories(ctx: &DomainContext) -> Value {
    let handler = CategoryReadHandler {
        db: ctx.conn.clone(),
    };
    match handler.handle_get_all_categories().await {
        Ok(cats) => {
            let cats: Vec<Value> = cats
                .into_iter()
                .map(|c| {
                    json!({
                        "id": c.id, "displayName": c.display_name, "slug": c.slug,
                        "categoryType": c.category_type, "parentId": c.parent_id,
                        "tagNames": c.tag_names, "rowVersion": c.row_version
                    })
                })
                .collect();
            ok(&Value::Array(cats).to_string())
        }
        Err(e) => app_err(e),
    }
}

fn arg_id(args: &Value) -> Result<Uuid, Value> {
    args.get("id")
        .and_then(Value::as_str)
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(|| err("VALIDATION", "id (uuid) required"))
}

async fn current_post(ctx: &DomainContext, args: &Value) -> Result<Value, Value> {
    let handler = PostReadHandler {
        db: ctx.conn.clone(),
    };
    let post = handler
        .handle_get_post(arg_id(args)?)
        .await
        .map_err(app_err)?;
    serde_json::to_value(post).map_err(|e| err("INTERNAL", &e.to_string()))
}

/// `get_post`: validates optional arguments, loads the post and renders it. Always answers
/// with a non-empty result: an unknown id is `NOT_FOUND`, a wrong argument type is `VALIDATION`.
async fn get_post(ctx: &DomainContext, args: &Value) -> Value {
    if let Err(e) = validate_get_post_args(args) {
        return e;
    }
    let id = match arg_id(args) {
        Ok(id) => id,
        Err(e) => return e,
    };
    let handler = PostReadHandler {
        db: ctx.conn.clone(),
    };
    let loaded = match handler.handle_get_post(id).await {
        Ok(post) => post,
        Err(AppError::NotFound) => return err("NOT_FOUND", &format!("post {id} not found")),
        Err(e) => return app_err(e),
    };
    let loaded = match serde_json::to_value(loaded) {
        Ok(v) => v,
        Err(e) => return err("INTERNAL", &e.to_string()),
    };
    match post_view(loaded, args) {
        Ok(post) => non_empty(ok(&post.to_string())),
        Err(e) => e,
    }
}

fn validate_get_post_args(args: &Value) -> Result<(), Value> {
    if args.get("language").is_some_and(|v| !v.is_string()) {
        return Err(err("VALIDATION", "language must be a string"));
    }
    if args.get("includeContent").is_some_and(|v| !v.is_boolean()) {
        return Err(err("VALIDATION", "includeContent must be a boolean"));
    }
    Ok(())
}

/// Last-resort guard: a tool result never carries empty text.
fn non_empty(result: Value) -> Value {
    if result["content"][0]["text"] == "" {
        return err("INTERNAL", "empty get_post result");
    }
    result
}

/// `get_post` output: adds `availableLanguages`; `language` narrows to one translation,
/// `includeContent=false` drops the content bodies.
fn post_view(mut post: Value, args: &Value) -> Result<Value, Value> {
    let mut langs: Vec<String> = post["translations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| t["languageCode"].as_str().map(str::to_string))
        .collect();
    langs.sort();
    let Some(root) = post.as_object_mut() else {
        return Err(err("INTERNAL", "post is not an object"));
    };
    if let Some(lang) = args.get("language").and_then(Value::as_str) {
        let found = root["translations"].as_array().and_then(|ts| {
            ts.iter()
                .find(|t| {
                    t["languageCode"]
                        .as_str()
                        .is_some_and(|c| c.eq_ignore_ascii_case(lang))
                })
                .cloned()
        });
        let Some(t) = found else {
            let list = if langs.is_empty() {
                "none".to_string()
            } else {
                langs.join(", ")
            };
            return Err(err(
                "LANGUAGE_NOT_FOUND",
                &format!("no '{lang}' translation; available: {list}"),
            ));
        };
        root.remove("content");
        root.remove("previewContent");
        root.remove("translations");
        root.insert(
            "translation".into(),
            json!({
                "languageCode": t["languageCode"], "title": t["title"], "slug": t["slug"],
                "previewContent": t["previewContent"], "content": t["content"]
            }),
        );
    }
    if args.get("includeContent") == Some(&Value::Bool(false)) {
        strip_content_bodies(root);
    }
    root.insert("availableLanguages".into(), json!(langs));
    Ok(post)
}

/// Drops every content body (source and translations) and flags the omission.
fn strip_content_bodies(root: &mut serde_json::Map<String, Value>) {
    root.remove("content");
    root.insert("contentOmitted".into(), Value::Bool(true));
    for t in root
        .get_mut("translations")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
    {
        if let Some(t) = t.as_object_mut() {
            t.remove("content");
        }
    }
    if let Some(t) = root.get_mut("translation").and_then(Value::as_object_mut) {
        t.remove("content");
    }
}

/// Same rule as the `save_post_translation` schema pattern `^[A-Za-z]{2,3}(-[A-Za-z0-9]{2,8})*$`.
/// Trust boundary: the code is stored and appears in public URLs.
fn valid_language(s: &str) -> bool {
    let mut parts = s.split('-');
    let first_ok = parts
        .next()
        .is_some_and(|p| (2..=3).contains(&p.len()) && p.chars().all(|c| c.is_ascii_alphabetic()));
    first_ok
        && parts.all(|p| (2..=8).contains(&p.len()) && p.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// Current record with the caller's fields laid over it, so partial edits keep the rest
/// (tags in particular: a missing tagNames would otherwise clear them). Translations are
/// left out: absent means "unchanged" to the modify handlers.
fn overlay(mut current: Value, args: &Value) -> Value {
    if let Some(base) = current.as_object_mut() {
        base.remove("translations");
        if let Some(fields) = args.as_object() {
            for (k, v) in fields {
                base.insert(k.clone(), v.clone());
            }
        }
    }
    current
}

async fn mutate_create_post(ctx: &DomainContext, actor: &AuthenticatedActor, args: Value) -> Value {
    let args = overlay(json!({"published": false, "thumbnailPaths": []}), &args);
    let Ok(body) = serde_json::from_value::<CreatePostRequest>(args) else {
        return err("VALIDATION", "invalid create_post arguments");
    };
    let handler = PostCreateHandler {
        db: ctx.conn.clone(),
    };
    match handler.handle_create_post(body, actor.email.clone()).await {
        Ok(id) => ok(&id.to_string()),
        Err(e) => app_err(e),
    }
}

/// Keeps only the allowed keys of an object argument.
fn pick_fields(args: &Value, allowed: &[&str]) -> Value {
    let picked = args
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(k, _)| allowed.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    Value::Object(picked)
}

async fn mutate_edit_post(ctx: &DomainContext, actor: &AuthenticatedActor, args: Value) -> Value {
    if args.get("translations").is_some() {
        return err(
            "VALIDATION",
            "edit_post does not change translations; use save_post_translation",
        );
    }
    let merged = match current_post(ctx, &args).await {
        Ok(post) => overlay(post, &pick_fields(&args, EDIT_POST_FIELDS)),
        Err(e) => return e,
    };
    let Ok(body) = serde_json::from_value::<ModifyPostRequest>(merged) else {
        return err("VALIDATION", "invalid edit_post arguments");
    };
    let handler = PostModifyHandler {
        db: ctx.conn.clone(),
    };
    match handler.handle_modify_post(body, actor.email.clone()).await {
        Ok(id) => ok(&id.to_string()),
        Err(e) => app_err(e),
    }
}

async fn mutate_publish(ctx: &DomainContext, actor: &AuthenticatedActor, args: Value) -> Value {
    let body = overlay(args, &json!({"published": true}));
    mutate_edit_post(ctx, actor, body).await
}

async fn mutate_create_category(
    ctx: &DomainContext,
    actor: &AuthenticatedActor,
    args: Value,
) -> Value {
    let Ok(body) = serde_json::from_value::<CreateCategoryRequest>(args) else {
        return err("VALIDATION", "invalid create_category arguments");
    };
    let handler = CategoryCreateHandler {
        db: ctx.conn.clone(),
    };
    match handler
        .handle_create_category_with_tags(body, actor.email.clone())
        .await
    {
        Ok(id) => ok(&id.to_string()),
        Err(e) => app_err(e),
    }
}

async fn mutate_edit_category(
    ctx: &DomainContext,
    actor: &AuthenticatedActor,
    args: Value,
) -> Value {
    let current = match arg_id(&args) {
        Ok(id) => {
            CategoryReadHandler {
                db: ctx.conn.clone(),
            }
            .handle_get_category(id)
            .await
        }
        Err(e) => return e,
    };
    let merged = match current.map(serde_json::to_value) {
        Ok(Ok(cat)) => overlay(cat, &args),
        Ok(Err(e)) => return err("INTERNAL", &e.to_string()),
        Err(e) => return app_err(e),
    };
    let Ok(body) = serde_json::from_value::<ModifyCategoryRequest>(merged) else {
        return err("VALIDATION", "invalid edit_category arguments");
    };
    let handler = CategoryModifyHandler {
        db: ctx.conn.clone(),
    };
    match handler
        .handle_modify_category(body, actor.email.clone())
        .await
    {
        Ok(id) => ok(&id.to_string()),
        Err(e) => app_err(e),
    }
}

async fn mutate_create_tag(ctx: &DomainContext, actor: &AuthenticatedActor, args: Value) -> Value {
    let Some(name) = args.get("name").and_then(Value::as_str) else {
        return err("VALIDATION", "name required");
    };
    match create_standalone_tag(ctx.conn.as_ref(), name, actor.email.clone()).await {
        Ok(id) => ok(&id.to_string()),
        Err(e) => app_err(e),
    }
}

async fn mutate_rename_tag(ctx: &DomainContext, actor: &AuthenticatedActor, args: Value) -> Value {
    let Some(id) = args
        .get("id")
        .and_then(Value::as_str)
        .and_then(|s| Uuid::parse_str(s).ok())
    else {
        return err("VALIDATION", "id required");
    };
    let Some(name) = args.get("name").and_then(Value::as_str) else {
        return err("VALIDATION", "name required");
    };
    match rename_standalone_tag(ctx.conn.as_ref(), id, name, actor.email.clone()).await {
        Ok(id) => ok(&id.to_string()),
        Err(e) => app_err(e),
    }
}

async fn mutate_save_translation(
    ctx: &DomainContext,
    actor: &AuthenticatedActor,
    args: Value,
) -> Value {
    let post_id = match arg_id(&args) {
        Ok(id) => id,
        Err(e) => return e,
    };
    let Some(language) = args
        .get("language")
        .and_then(Value::as_str)
        .filter(|l| valid_language(l))
    else {
        return err("VALIDATION", "language (e.g. de, vi, pt-BR) required");
    };
    let text = |field: &str| args.get(field).and_then(Value::as_str).map(str::to_string);
    let (Some(title), Some(content)) = (text("title"), text("content")) else {
        return err("VALIDATION", "title and content (strings) required");
    };
    let req = SavePostTranslationRequest {
        post_id,
        language_code: language.to_string(),
        title,
        preview_content: text("previewContent"),
        content,
    };
    match save_post_translation(
        ctx.conn.as_ref(),
        req,
        actor.email.clone().unwrap_or_default(),
    )
    .await
    {
        Ok(saved) => ok(&json!({
            "translationId": saved.translation_id,
            "language": saved.language_code,
            "replaced": saved.replaced
        })
        .to_string()),
        Err(e) => app_err(e),
    }
}

fn ok(text: &str) -> Value {
    json!({"content":[{"type":"text","text": text}],"isError":false})
}

fn err(code: &str, message: &str) -> Value {
    json!({"content":[{"type":"text","text": format!("{code}: {message}")}],"isError":true})
}

fn app_err(e: AppError) -> Value {
    err("DOMAIN", &e.to_string())
}
