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
    "contentFormat",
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
    let markdown = json!({"type": "string", "description": "GitHub-style Markdown, stored exactly as sent. Safe inline HTML is allowed; a mermaid code fence draws a diagram"});
    let markdown_format = json!({"type": "string", "enum": ["markdown"], "description": "Format of the content you send. New or changed content must be markdown"});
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
        with_output_schema(tool("get_post", "Read one post by id: full content, tags, category, publish state, every translation and availableLanguages. contentFormat says whether a body is markdown or, for an article not converted yet, html. Pass language to get only that translation (no source body); pass includeContent=false to omit content bodies (the result then has contentOmitted: true); pass includeTranslations=false to leave out the translations array and keep the source body. Use rowVersion from this result when calling edit_post.", obj(json!({"id": id, "language": {"type": "string"}, "includeContent": {"type": "boolean", "default": true}, "includeTranslations": {"type": "boolean", "default": true}}), &["id"]), read_only()), post_output_schema()),
        tool("list_categories", "List categories (use an id as categoryId for create_post)", json!({"type": "object", "properties": {}}), read_only()),
        tool("create_post", "Create a post. content is GitHub-style Markdown and contentFormat must be markdown.", obj(json!({
            "title": {"type": "string"},
            "content": markdown,
            "contentFormat": markdown_format,
            "previewContent": {"type": "string"},
            "categoryId": id,
            "published": {"type": "boolean", "default": false},
            "tagNames": tags,
            "thumbnailPaths": {"type": "array", "items": {"type": "string"}, "default": []}
        }), &["title", "content", "contentFormat", "categoryId"]), write(false, false)),
        tool("edit_post", "Edit a post's source-language fields; only the fields given change. content replaces the whole body: read it with get_post, revise, and send the full text. New content is GitHub-style Markdown: send contentFormat markdown with it. An older post may still be html (see contentFormat in get_post); sending Markdown content for it converts the post to markdown. Pass rowVersion from get_post so a concurrent edit is rejected instead of overwritten. Translations are not edited here; use save_post_translation.", obj(json!({
            "id": id,
            "title": {"type": "string"},
            "content": markdown,
            "contentFormat": {"type": "string", "enum": ["markdown"], "description": "Required with content, and not accepted without it"},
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
        tool("save_post_translation", "Save a translation of a post that you produced (read the source with get_post {id}). Creates the language or replaces the existing one. Send GitHub-style Markdown with contentFormat markdown, also when the source is still html (see contentFormat in get_post): translate its HTML into Markdown. Replacing an html translation converts it. The server refuses a translation that drops more than half of the source's paragraphs, list items and table cells, uses raw HTML elements the source does not have, or contains event handlers or javascript:, vbscript: or data: addresses.", obj(json!({"id": id, "language": {"type": "string", "pattern": "^[A-Za-z]{2,3}(-[A-Za-z0-9]{2,8})*$"}, "title": {"type": "string"}, "previewContent": {"type": "string"}, "content": markdown, "contentFormat": markdown_format}), &["id", "language", "title", "content", "contentFormat"]), write(true, true)),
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

/// Adds the `outputSchema` that the tool's `structuredContent` follows.
fn with_output_schema(mut tool: Value, schema: Value) -> Value {
    tool["outputSchema"] = schema;
    tool
}

/// Shape of a `get_post` result. It follows `PostReadResponse` plus the changes `post_view`
/// makes. Fields that depend on the arguments are declared but not required. No format, length
/// or `additionalProperties` rule: odd stored data and fields added later must stay valid.
fn post_output_schema() -> Value {
    let string = json!({"type": "string"});
    let nullable_string = json!({"type": ["string", "null"]});
    let strings = json!({"type": "array", "items": string});
    let mut translation = translation_schema(&[]);
    translation["description"] =
        json!("The requested translation. Present only when language is given");
    let properties = json!({
        "id": string,
        "title": string,
        "slug": string,
        "categoryId": string,
        "createdBy": string,
        "createdAt": string,
        "published": {"type": "boolean"},
        "rowVersion": {"type": "integer", "description": "Pass it to edit_post so a concurrent edit is rejected"},
        "lastModifiedBy": {"type": ["string", "null"], "description": "null until the first edit"},
        "lastModifiedAt": {"type": ["string", "null"], "description": "null until the first edit"},
        "thumbnailPaths": strings,
        "tagNames": strings,
        "tags": {"type": "array", "items": tag_schema(&string, &nullable_string)},
        "availableLanguages": {"type": "array", "items": string, "description": "Sorted language codes of the stored translations"},
        "previewContent": {"type": ["string", "null"], "description": "Absent when language is given"},
        "content": {"type": "string", "description": "The article body. Absent when language is given or includeContent is false"},
        "contentFormat": content_format_schema("Format of content. With language, the format of the source body, which is left out"),
        "translations": {"type": "array", "items": translation_schema(&["id", "postId"]), "description": "Every translation. Absent when language is given or includeTranslations is false"},
        "translation": translation,
        "contentOmitted": {"type": "boolean", "description": "true when includeContent is false, absent otherwise"}
    });
    let required = [
        "id",
        "title",
        "slug",
        "categoryId",
        "createdBy",
        "createdAt",
        "published",
        "rowVersion",
        "lastModifiedBy",
        "lastModifiedAt",
        "thumbnailPaths",
        "tagNames",
        "tags",
        "availableLanguages",
        "contentFormat",
    ];
    obj(properties, &required)
}

/// `html` is an article written before Markdown; every new or changed body is `markdown`.
fn content_format_schema(description: &str) -> Value {
    json!({"type": "string", "enum": ["html", "markdown"], "description": description})
}

fn tag_schema(string: &Value, nullable_string: &Value) -> Value {
    let properties = json!({
        "id": string,
        "name": string,
        "slug": string,
        "createdBy": string,
        "createdAt": string,
        "lastModifiedBy": nullable_string,
        "lastModifiedAt": nullable_string
    });
    let required = [
        "id",
        "name",
        "slug",
        "createdBy",
        "createdAt",
        "lastModifiedBy",
        "lastModifiedAt",
    ];
    obj(properties, &required)
}

/// One translation. `id_fields` are the extra required ids that only an item of `translations`
/// has; the single `translation` result leaves them out.
fn translation_schema(id_fields: &[&str]) -> Value {
    let mut required = id_fields.to_vec();
    required.extend(["languageCode", "title", "slug", "previewContent"]);
    let mut properties: serde_json::Map<String, Value> = required
        .iter()
        .map(|field| (field.to_string(), json!({"type": "string"})))
        .collect();
    properties.insert(
        "content".into(),
        json!({"type": "string", "description": "The translated body. Absent when includeContent is false"}),
    );
    properties.insert(
        "contentFormat".into(),
        content_format_schema("Format of this translation's content"),
    );
    required.push("contentFormat");
    obj(Value::Object(properties), &required)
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

/// Runs one tool. Every result passes through `finish`, so a caller never receives an
/// empty or oversized result.
pub async fn call(
    ctx: &DomainContext,
    actor: &AuthenticatedActor,
    name: &str,
    args: Value,
    allow_mutations: bool,
    max_result_bytes: usize,
) -> Value {
    let result = route(ctx, actor, name, args, allow_mutations, max_result_bytes).await;
    finish(result, max_result_bytes)
}

async fn route(
    ctx: &DomainContext,
    actor: &AuthenticatedActor,
    name: &str,
    args: Value,
    allow_mutations: bool,
    max_result_bytes: usize,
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
        "get_post" => get_post(ctx, &args, max_result_bytes).await,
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
/// with a non-empty result. A success carries the post twice, as JSON text and as
/// `structuredContent`; `max_bytes` measures the text only. An unknown id is `NOT_FOUND`, a
/// wrong argument type is `VALIDATION`, a text over `max_bytes` is `RESULT_TOO_LARGE` (never
/// truncated). Every error carries a ` Next step:` suffix.
async fn get_post(ctx: &DomainContext, args: &Value, max_bytes: usize) -> Value {
    if let Err(e) = validate_get_post_args(args) {
        return e;
    }
    let Some(id) = args
        .get("id")
        .and_then(Value::as_str)
        .and_then(|s| Uuid::parse_str(s).ok())
    else {
        return with_next_step(
            "VALIDATION",
            "id (uuid) required",
            "pass the post id from list_posts",
        );
    };
    let handler = PostReadHandler {
        db: ctx.conn.clone(),
    };
    let loaded = match handler.handle_get_post(id).await {
        Ok(post) => post,
        Err(AppError::NotFound) => {
            return with_next_step(
                "NOT_FOUND",
                &format!("post {id} not found"),
                "check the id with list_posts",
            )
        }
        Err(e) => {
            return with_next_step(
                "DOMAIN",
                &e.to_string(),
                "retry, then report the time to the CMS operator",
            )
        }
    };
    let loaded = match serde_json::to_value(loaded) {
        Ok(v) => v,
        Err(e) => {
            tracing::error!(post_id = %id, error = %e, "get_post serialisation failed");
            return with_next_step(
                "INTERNAL",
                "post could not be serialised",
                "report the post id and time to the CMS operator",
            );
        }
    };
    let post = match post_view(loaded, args) {
        Ok(post) => post,
        Err(e) => return e,
    };
    let text = post.to_string();
    if text.len() > max_bytes {
        return get_post_too_large(text.len(), max_bytes, &available_languages(&post));
    }
    ok_structured(&text, post)
}

fn validate_get_post_args(args: &Value) -> Result<(), Value> {
    if args.get("language").is_some_and(|v| !v.is_string()) {
        return Err(with_next_step(
            "VALIDATION",
            "language must be a string",
            "pass a language code such as de, or omit it",
        ));
    }
    for flag in ["includeContent", "includeTranslations"] {
        if args.get(flag).is_some_and(|v| !v.is_boolean()) {
            return Err(with_next_step(
                "VALIDATION",
                &format!("{flag} must be a boolean"),
                "pass true or false",
            ));
        }
    }
    Ok(())
}

/// Language codes listed in a rendered post's `availableLanguages`.
fn available_languages(post: &Value) -> Vec<String> {
    post["availableLanguages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|l| l.as_str().map(str::to_string))
        .collect()
}

/// `RESULT_TOO_LARGE` for `get_post`: names the size, the limit and the part-wise read path.
fn get_post_too_large(size: usize, limit: usize, langs: &[String]) -> Value {
    let list = if langs.is_empty() {
        "none".to_string()
    } else {
        langs.join(", ")
    };
    with_next_step(
        "RESULT_TOO_LARGE",
        &format!("get_post result is {size} bytes, over this server's limit of {limit} bytes. Nothing was truncated"),
        &format!("call get_post {{id, includeTranslations:false}} for the source, then get_post {{id, language}} for each of: {list}"),
    )
}

/// Last-resort guard for every tool: a result is never empty or malformed, and never larger
/// than `max_bytes` (an oversized result is replaced by an error, never truncated).
fn finish(result: Value, max_bytes: usize) -> Value {
    let text = result["content"][0]["text"].as_str().unwrap_or("");
    let well_formed = result["content"][0]["type"] == "text"
        && !text.is_empty()
        && result["isError"].is_boolean();
    if !well_formed {
        return with_next_step(
            "INTERNAL",
            "empty tool result",
            "report the tool name and time to the CMS operator",
        );
    }
    if text.len() > max_bytes {
        return with_next_step(
            "RESULT_TOO_LARGE",
            &format!("tool result is {} bytes, over this server's limit of {max_bytes} bytes. Nothing was truncated", text.len()),
            "ask for less data (a smaller limit or a single item)",
        );
    }
    result
}

/// `get_post` output: adds `availableLanguages`; `language` narrows to one translation (and
/// wins over `includeTranslations`), `includeTranslations=false` drops the translations
/// array, `includeContent=false` drops the content bodies.
fn post_view(mut post: Value, args: &Value) -> Result<Value, Value> {
    let mut langs: Vec<String> = post["translations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| t["languageCode"].as_str().map(str::to_string))
        .collect();
    langs.sort();
    let Some(root) = post.as_object_mut() else {
        return Err(with_next_step(
            "INTERNAL",
            "post is not an object",
            "report the post id and time to the CMS operator",
        ));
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
            return Err(with_next_step(
                "LANGUAGE_NOT_FOUND",
                &format!("no '{lang}' translation; available: {list}"),
                "retry with one of the available codes, or omit language",
            ));
        };
        root.remove("content");
        root.remove("previewContent");
        root.remove("translations");
        root.insert(
            "translation".into(),
            json!({
                "languageCode": t["languageCode"], "title": t["title"], "slug": t["slug"],
                "previewContent": t["previewContent"], "content": t["content"],
                "contentFormat": t["contentFormat"]
            }),
        );
    }
    if args.get("includeTranslations") == Some(&Value::Bool(false)) {
        root.remove("translations");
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
/// left out: absent means "unchanged" to the modify handlers. The stored contentFormat is
/// dropped too: new text needs a format the caller declares, never one it did not send.
fn overlay(mut current: Value, args: &Value) -> Value {
    if let Some(base) = current.as_object_mut() {
        base.remove("translations");
        base.remove("contentFormat");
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
    if args.get("contentFormat").is_some() && args.get("content").is_none() {
        return err(
            "VALIDATION",
            "contentFormat describes content; send both or neither",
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
        content_format: text("contentFormat"),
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

/// A success that carries `value` as `structuredContent`; `text` must be its JSON. The value is
/// assigned, not put inside `json!`, because that macro would copy the whole article.
fn ok_structured(text: &str, value: Value) -> Value {
    let mut result = ok(text);
    result["structuredContent"] = value;
    result
}

fn err(code: &str, message: &str) -> Value {
    json!({"content":[{"type":"text","text": format!("{code}: {message}")}],"isError":true})
}

fn app_err(e: AppError) -> Value {
    err("DOMAIN", &e.to_string())
}

/// Error text `<code>: <message>. Next step: <next>.`; the one place that builds the suffix.
/// Used by `get_post` only, so the other tools keep their texts.
fn with_next_step(code: &str, message: &str, next: &str) -> Value {
    err(code, &format!("{message}. Next step: {next}."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(result: &Value) -> &str {
        result["content"][0]["text"].as_str().unwrap()
    }

    #[test]
    fn finish_empty_result_becomes_internal_error() {
        let out = finish(json!({"content": [], "isError": false}), usize::MAX);
        assert_eq!(out["isError"], true);
        assert!(
            text(&out).starts_with("INTERNAL: empty tool result"),
            "{out}"
        );
        assert_eq!(finish(ok(""), usize::MAX)["isError"], true);
        let no_flag = finish(json!({"content":[{"type":"text","text":"x"}]}), usize::MAX);
        assert_eq!(no_flag["isError"], true);
    }

    #[test]
    fn finish_keeps_a_good_result_and_replaces_an_oversized_one() {
        let good = ok("hello");
        assert_eq!(finish(good.clone(), 5), good);
        let big = finish(ok("hello!"), 5);
        assert_eq!(big["isError"], true);
        assert!(text(&big).starts_with("RESULT_TOO_LARGE: tool result is 6 bytes"));
        assert!(text(&big).contains("limit of 5 bytes. Nothing was truncated"));
    }

    #[test]
    fn finish_drops_structured_content_of_an_oversized_result() {
        let post = json!({"content": "body"});
        let text_form = post.to_string();
        let result = ok_structured(&text_form, post);
        assert_eq!(finish(result.clone(), text_form.len()), result);
        let out = finish(result, text_form.len() - 1);
        assert_eq!(out["isError"], true);
        assert!(text(&out).starts_with("RESULT_TOO_LARGE: "), "{out}");
        assert!(out.get("structuredContent").is_none(), "{out}");
    }

    #[test]
    fn with_next_step_builds_the_exact_text() {
        let out = with_next_step("VALIDATION", "id (uuid) required", "pass the post id");
        assert_eq!(out["isError"], true);
        assert_eq!(
            text(&out),
            "VALIDATION: id (uuid) required. Next step: pass the post id."
        );
    }

    #[test]
    fn get_post_too_large_names_size_limit_and_languages() {
        let langs = vec!["de".to_string(), "vi".to_string()];
        let out = get_post_too_large(9000, 4096, &langs);
        assert_eq!(
            text(&out),
            "RESULT_TOO_LARGE: get_post result is 9000 bytes, over this server's limit of 4096 bytes. Nothing was truncated. Next step: call get_post {id, includeTranslations:false} for the source, then get_post {id, language} for each of: de, vi."
        );
        assert!(text(&get_post_too_large(1, 0, &[])).contains("each of: none."));
    }

    #[test]
    fn post_view_include_translations_false_keeps_source_and_languages() {
        let post = json!({"id": "x", "content": "src", "translations": [
            {"languageCode": "de", "content": "d"}]});
        let out = post_view(post.clone(), &json!({"includeTranslations": false})).unwrap();
        assert!(out.get("translations").is_none());
        assert_eq!(out["content"], "src");
        assert_eq!(out["availableLanguages"], json!(["de"]));
        let by_language = post_view(
            post,
            &json!({"includeTranslations": false, "language": "de"}),
        )
        .unwrap();
        assert_eq!(by_language["translation"]["content"], "d");
    }

    #[test]
    fn get_post_argument_errors_carry_a_next_step() {
        for args in [
            json!({"language": 5}),
            json!({"includeContent": "x"}),
            json!({"includeTranslations": "no"}),
        ] {
            let out = validate_get_post_args(&args).unwrap_err();
            assert!(text(&out).starts_with("VALIDATION: "), "{out}");
            assert!(text(&out).contains(". Next step: "), "{out}");
        }
    }
}
