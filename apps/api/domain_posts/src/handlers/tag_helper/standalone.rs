//! Standalone tag create/rename for MCP. Does not reuse content-workflow merge.

use sea_orm::{
    ActiveModelTrait, ConnectionTrait, DatabaseConnection, DbErr, EntityTrait, Set,
    TransactionTrait,
};
use uuid::Uuid;

use crate::domain::datetime_generator::generate_vietnam_now;
use crate::domain::error::AppError;
use crate::domain::extensions::StringExtension;
use crate::entities::{tags, Tags};

pub fn normalize_name(name: &str) -> String {
    name.trim().to_string()
}

pub fn names_conflict(a: &str, b: &str) -> bool {
    normalize_name(a).eq_ignore_ascii_case(&normalize_name(b))
}

async fn existing_conflict(
    conn: &impl ConnectionTrait,
    display: &str,
    exclude_id: Option<Uuid>,
) -> Result<bool, DbErr> {
    let slug = display.to_slug();
    let rows = Tags::find().all(conn).await?;
    Ok(rows.into_iter().any(|row| {
        if Some(row.id) == exclude_id {
            return false;
        }
        names_conflict(&row.name, display) || row.slug == slug
    }))
}

pub async fn create_standalone_tag(
    conn: &DatabaseConnection,
    name: &str,
    actor_email: Option<String>,
) -> Result<Uuid, AppError> {
    let display = normalize_name(name);
    if display.is_empty() {
        return Err(AppError::Validation(
            "name".to_string(),
            "empty after trim".to_string(),
        ));
    }
    conn.transaction::<_, Uuid, AppError>(|tx| {
        Box::pin(async move {
            if existing_conflict(tx, &display, None).await? {
                return Err(AppError::Conflict(
                    "tag name or slug already exists".to_string(),
                ));
            }
            let id = Uuid::new_v4();
            let model = tags::ActiveModel {
                id: Set(id),
                name: Set(display.clone()),
                slug: Set(display.to_slug()),
                created_by: Set(actor_email.unwrap_or_else(|| "System".to_string())),
                created_at: Set(generate_vietnam_now()),
                ..Default::default()
            };
            model.insert(tx).await.map_err(AppError::from)?;
            Ok(id)
        })
    })
    .await
    .map_err(|e| match e {
        sea_orm::TransactionError::Connection(db) => AppError::from(db),
        sea_orm::TransactionError::Transaction(app) => app,
    })
}

pub async fn rename_standalone_tag(
    conn: &DatabaseConnection,
    id: Uuid,
    name: &str,
    actor_email: Option<String>,
) -> Result<Uuid, AppError> {
    let display = normalize_name(name);
    if display.is_empty() {
        return Err(AppError::Validation(
            "name".to_string(),
            "empty after trim".to_string(),
        ));
    }
    conn.transaction::<_, Uuid, AppError>(|tx| {
        Box::pin(async move {
            let Some(existing) = Tags::find_by_id(id).one(tx).await? else {
                return Err(AppError::NotFound);
            };
            if existing_conflict(tx, &display, Some(id)).await? {
                return Err(AppError::Conflict(
                    "tag name or slug already exists".to_string(),
                ));
            }
            let mut model: tags::ActiveModel = existing.into();
            model.name = Set(display.clone());
            model.slug = Set(display.to_slug());
            model.last_modified_by = Set(Some(actor_email.unwrap_or_else(|| "System".to_string())));
            model.last_modified_at = Set(Some(generate_vietnam_now()));
            model.update(tx).await.map_err(AppError::from)?;
            Ok(id)
        })
    })
    .await
    .map_err(|e| match e {
        sea_orm::TransactionError::Connection(db) => AppError::from(db),
        sea_orm::TransactionError::Transaction(app) => app,
    })
}

pub async fn has_normalized_collisions(conn: &DatabaseConnection) -> Result<bool, DbErr> {
    let rows = Tags::find().all(conn).await?;
    for (i, a) in rows.iter().enumerate() {
        for b in rows.iter().skip(i + 1) {
            if names_conflict(&a.name, &b.name) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use test_helpers::{setup_test_space, ContainerAsyncPostgresEx};

    #[tokio::test]
    async fn standalone_create_conflicts_case_and_trim() {
        let space = setup_test_space().await;
        let db = space.postgres.get_database_connection().await;
        let id = create_standalone_tag(&db, "News", Some("a@x".into()))
            .await
            .unwrap();
        let err = create_standalone_tag(&db, "  nEwS  ", Some("a@x".into()))
            .await
            .unwrap_err();
        assert!(matches!(err, AppError::Conflict(_)));
        let still = Tags::find_by_id(id).one(&db).await.unwrap().unwrap();
        assert_eq!(still.name, "News");
        let mine = create_standalone_tag(&db, "My News", Some("a@x".into()))
            .await
            .unwrap();
        let saved = Tags::find_by_id(mine).one(&db).await.unwrap().unwrap();
        assert_eq!(saved.name, "My News");
    }

    #[tokio::test]
    async fn rename_keeps_id_and_conflicts() {
        let space = setup_test_space().await;
        let db = space.postgres.get_database_connection().await;
        let news = create_standalone_tag(&db, "News", Some("a@x".into()))
            .await
            .unwrap();
        let other = create_standalone_tag(&db, "Other", Some("a@x".into()))
            .await
            .unwrap();
        let err = rename_standalone_tag(&db, other, "  nEwS  ", Some("a@x".into()))
            .await
            .unwrap_err();
        assert!(matches!(err, AppError::Conflict(_)));
        let renamed = rename_standalone_tag(&db, other, "My News", Some("a@x".into()))
            .await
            .unwrap();
        assert_eq!(renamed, other);
        assert_ne!(renamed, news);
        let saved = Tags::find_by_id(other).one(&db).await.unwrap().unwrap();
        assert_eq!(saved.name, "My News");
    }

    #[tokio::test]
    async fn concurrent_normalized_names_at_most_one_success() {
        let space = setup_test_space().await;
        let db = Arc::new(space.postgres.get_database_connection().await);
        let a = {
            let db = db.clone();
            tokio::spawn(async move { create_standalone_tag(db.as_ref(), "Alpha", None).await })
        };
        let b = {
            let db = db.clone();
            tokio::spawn(async move { create_standalone_tag(db.as_ref(), "  aLpHa  ", None).await })
        };
        let ra = a.await.unwrap();
        let rb = b.await.unwrap();
        let successes = [&ra, &rb].iter().filter(|r| r.is_ok()).count();
        assert!(successes <= 1);
        let count = Tags::find()
            .all(db.as_ref())
            .await
            .unwrap()
            .into_iter()
            .filter(|t| t.name.trim().eq_ignore_ascii_case("alpha"))
            .count();
        assert!(count <= 1);
    }
}
