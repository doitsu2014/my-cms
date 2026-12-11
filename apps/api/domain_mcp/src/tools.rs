use domain_interface::{AuthenticatedActor, DomainContext};
use domain_posts::domain::error::AppError;
use domain_posts::handlers::category::create::create_handler::{
    CategoryCreateHandler, CategoryCreateHandlerTrait,
};
use domain_posts::handlers::category::create::create_request::CreateCategoryRequest;
use domain_posts::handlers::category::modify::modify_handler::{
    CategoryModifyHandler, CategoryModifyHandlerTrait,
};
use domain_posts::handlers::category::modify::modify_request::ModifyCategoryRequest;
use domain_posts::handlers::post::create::{
    CreatePostRequest, PostCreateHandler, PostCreateHandlerTrait,
};
use domain_posts::handlers::post::modify::{
    ModifyPostRequest, PostModifyHandler, PostModifyHandlerTrait,
};
use domain_posts::handlers::tag_helper::{create_standalone_tag, rename_standalone_tag};
use serde_json::{json, Value};
use uuid::Uuid;

pub fn catalog() -> Vec<Value> {
    vec![
        tool("list_posts", "List posts (bounded read)"),
        tool("get_post", "Read a post by id"),
        tool("create_post", "Create a post"),
        tool("edit_post", "Edit a post"),
        tool("publish_post", "Publish a post"),
        tool("create_category", "Create a category"),
        tool("edit_category", "Edit a category"),
        tool("create_tag", "Standalone tag create (trim + case-insensitive unique)"),
        tool("rename_tag", "Standalone tag rename"),
        tool("assign_tags_to_post", "Assign tags to a post (transactional with update)"),
        tool("assign_tags_to_category", "Assign tags to a category"),
    ]
}

fn tool(name: &str, description: &str) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": { "type": "object" }
    })
}

pub async fn call(
    ctx: &DomainContext,
    actor: &AuthenticatedActor,
    name: &str,
    args: Value,
    allow_mutations: bool,
) -> Value {
    let mutating = !matches!(name, "list_posts" | "get_post");
    if mutating && !allow_mutations {
        return err("MUTATIONS_FAIL_CLOSED", "remote mutations are fail-closed until human security review");
    }
    match name {
        "list_posts" => json!({"content":[{"type":"text","text":"use REST/GraphQL for unbounded lists; MCP list is a stub of authorized session"}],"isError":false}),
        "get_post" => {
            let Some(id) = args.get("id").and_then(Value::as_str) else {
                return err("VALIDATION", "id required");
            };
            json!({"content":[{"type":"text","text":id}],"isError":false})
        }
        "create_post" => mutate_create_post(ctx, actor, args).await,
        "edit_post" => mutate_edit_post(ctx, actor, args).await,
        "publish_post" => mutate_publish(ctx, actor, args).await,
        "create_category" => mutate_create_category(ctx, actor, args).await,
        "edit_category" => mutate_edit_category(ctx, actor, args).await,
        "create_tag" => mutate_create_tag(ctx, actor, args).await,
        "rename_tag" => mutate_rename_tag(ctx, actor, args).await,
        "assign_tags_to_post" => mutate_edit_post(ctx, actor, args).await,
        "assign_tags_to_category" => mutate_edit_category(ctx, actor, args).await,
        other => err("UNKNOWN_TOOL", &format!("unknown tool {other}")),
    }
}

async fn mutate_create_post(ctx: &DomainContext, actor: &AuthenticatedActor, args: Value) -> Value {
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
    let Ok(body) = serde_json::from_value::<ModifyPostRequest>(args) else {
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
    let mut body: Value = args;
    if let Some(obj) = body.as_object_mut() {
        obj.insert("isPublished".to_string(), json!(true));
        obj.insert("published".to_string(), json!(true));
    }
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
    let Ok(body) = serde_json::from_value::<ModifyCategoryRequest>(args) else {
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
