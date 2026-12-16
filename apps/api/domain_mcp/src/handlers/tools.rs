use domain_interface::{AuthenticatedActor, DomainContext};
use domain_posts::commands::{
    create_standalone_tag, rename_standalone_tag, AppError, CategoryCreateHandler,
    CategoryCreateHandlerTrait, CategoryModifyHandler, CategoryModifyHandlerTrait,
    CategoryReadHandler, CategoryReadHandlerTrait, CreateCategoryRequest, CreatePostRequest,
    ModifyCategoryRequest, ModifyPostRequest, PostCreateHandler, PostCreateHandlerTrait,
    PostModifyHandler, PostModifyHandlerTrait, PostReadHandler, PostReadHandlerTrait,
};
use serde_json::{json, Value};
use uuid::Uuid;

const LIST_DEFAULT: usize = 20;
const LIST_MAX: usize = 100;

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
        })),
        tool("get_post", "Read a full post by id", obj(json!({"id": id}), &["id"])),
        tool("list_categories", "List categories (use an id as categoryId for create_post)", json!({"type": "object", "properties": {}})),
        tool("create_post", "Create a post", obj(json!({
            "title": {"type": "string"},
            "content": {"type": "string"},
            "previewContent": {"type": "string"},
            "categoryId": id,
            "published": {"type": "boolean", "default": false},
            "tagNames": tags,
            "thumbnailPaths": {"type": "array", "items": {"type": "string"}, "default": []}
        }), &["title", "content", "categoryId"])),
        tool("edit_post", "Edit a post; only the fields given change", obj(json!({
            "id": id,
            "title": {"type": "string"},
            "content": {"type": "string"},
            "previewContent": {"type": "string"},
            "categoryId": id,
            "published": {"type": "boolean"},
            "tagNames": tags,
            "thumbnailPaths": {"type": "array", "items": {"type": "string"}},
            "rowVersion": row_version
        }), &["id"])),
        tool("publish_post", "Publish a post", obj(json!({"id": id, "rowVersion": row_version}), &["id"])),
        tool("create_category", "Create a category", obj(json!({
            "displayName": {"type": "string"},
            "categoryType": category_type,
            "parentId": id,
            "tagNames": tags
        }), &["displayName", "categoryType"])),
        tool("edit_category", "Edit a category; only the fields given change", obj(json!({
            "id": id,
            "displayName": {"type": "string"},
            "categoryType": category_type,
            "parentId": id,
            "tagNames": tags,
            "rowVersion": row_version
        }), &["id"])),
        tool("create_tag", "Standalone tag create (trim + case-insensitive unique)", obj(json!({"name": {"type": "string"}}), &["name"])),
        tool("rename_tag", "Standalone tag rename", obj(json!({"id": id, "name": {"type": "string"}}), &["id", "name"])),
        tool("assign_tags_to_post", "Replace a post's tags (transactional with update)", obj(json!({"id": id, "tagNames": tags}), &["id", "tagNames"])),
        tool("assign_tags_to_category", "Replace a category's tags", obj(json!({"id": id, "tagNames": tags}), &["id", "tagNames"])),
    ]
}

fn obj(properties: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": properties, "required": required})
}

fn tool(name: &str, description: &str, input_schema: Value) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": input_schema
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
        return err("MUTATIONS_FAIL_CLOSED", "remote mutations are fail-closed until human security review");
    }
    match name {
        "list_posts" => list_posts(ctx, &args).await,
        "get_post" => match current_post(ctx, &args).await {
            Ok(post) => ok(&post.to_string()),
            Err(e) => e,
        },
        "list_categories" => list_categories(ctx).await,
        "create_post" => mutate_create_post(ctx, actor, args).await,
        "edit_post" | "assign_tags_to_post" => mutate_edit_post(ctx, actor, args).await,
        "publish_post" => mutate_publish(ctx, actor, args).await,
        "create_category" => mutate_create_category(ctx, actor, args).await,
        "edit_category" | "assign_tags_to_category" => mutate_edit_category(ctx, actor, args).await,
        "create_tag" => mutate_create_tag(ctx, actor, args).await,
        "rename_tag" => mutate_rename_tag(ctx, actor, args).await,
        other => err("UNKNOWN_TOOL", &format!("unknown tool {other}")),
    }
}

// ponytail: loads every post then pages in memory; push limit/offset into SQL if post count grows large.
async fn list_posts(ctx: &DomainContext, args: &Value) -> Value {
    let published = args.get("published").and_then(Value::as_bool);
    let limit = args.get("limit").and_then(Value::as_u64).map_or(LIST_DEFAULT, |n| n as usize).clamp(1, LIST_MAX);
    let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let handler = PostReadHandler { db: ctx.conn.clone() };
    let mut posts = match handler.handle_get_posts_with_filtering(None, published).await {
        Ok(p) => p,
        Err(e) => return app_err(e),
    };
    posts.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    let total = posts.len();
    let page: Vec<Value> = posts
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|p| json!({
            "id": p.id, "title": p.title, "slug": p.slug, "published": p.published,
            "categoryId": p.category_id, "tagNames": p.tag_names, "rowVersion": p.row_version,
            "createdAt": p.created_at, "lastModifiedAt": p.last_modified_at
        }))
        .collect();
    ok(&json!({"total": total, "offset": offset, "limit": limit, "posts": page}).to_string())
}

async fn list_categories(ctx: &DomainContext) -> Value {
    let handler = CategoryReadHandler { db: ctx.conn.clone() };
    match handler.handle_get_all_categories().await {
        Ok(cats) => {
            let cats: Vec<Value> = cats
                .into_iter()
                .map(|c| json!({
                    "id": c.id, "displayName": c.display_name, "slug": c.slug,
                    "categoryType": c.category_type, "parentId": c.parent_id,
                    "tagNames": c.tag_names, "rowVersion": c.row_version
                }))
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
    let handler = PostReadHandler { db: ctx.conn.clone() };
    let post = handler.handle_get_post(arg_id(args)?).await.map_err(app_err)?;
    serde_json::to_value(post).map_err(|e| err("INTERNAL", &e.to_string()))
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

async fn mutate_edit_post(ctx: &DomainContext, actor: &AuthenticatedActor, args: Value) -> Value {
    let merged = match current_post(ctx, &args).await {
        Ok(post) => overlay(post, &args),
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
        Ok(id) => CategoryReadHandler { db: ctx.conn.clone() }.handle_get_category(id).await,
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
    let Some(id) = args.get("id").and_then(Value::as_str).and_then(|s| Uuid::parse_str(s).ok()) else {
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

fn ok(text: &str) -> Value {
    json!({"content":[{"type":"text","text": text}],"isError":false})
}

fn err(code: &str, message: &str) -> Value {
    json!({"content":[{"type":"text","text": format!("{code}: {message}")}],"isError":true})
}

fn app_err(e: AppError) -> Value {
    err("DOMAIN", &e.to_string())
}
