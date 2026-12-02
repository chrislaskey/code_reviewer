//! A post's reactions: `app_core::app::posts_reactions` as JSON, for the
//! request's user. A list answers which reactions the user may take back
//! beside them, see `app_core::permissions`.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use uuid::Uuid;

use app_core::app::posts_reactions::{self, PostReactionError, PostReactionsListed};
use app_core::app::reactions::ReactionNew;
use app_core::data::app_posts_reactions::PostReaction;
use app_core::deployment::Deployment;
use app_core::permissions;

use crate::api_error::ApiError;
use crate::user_auth::CurrentUser;

/// What a request gives: the community it is given in, and the reaction.
#[derive(Deserialize)]
pub struct PostReactionFields {
    pub community_id: Uuid,
    pub reaction: ReactionNew,
}

/// What a list asks: the community whose reactions it counts.
#[derive(Deserialize)]
pub struct PostReactionsQuery {
    pub community_id: Uuid,
}

pub async fn list(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(post_id): Path<Uuid>,
    Query(query): Query<PostReactionsQuery>,
) -> Result<Json<PostReactionsListed>, ApiError> {
    let reactions = posts_reactions::list(&deployment, &user, post_id, query.community_id).await?;
    let access = permissions::of_user(&deployment, &user)
        .await
        .map_err(PostReactionError::from)?;
    Ok(Json(PostReactionsListed::new(&access, &user, reactions)))
}

pub async fn create(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path(post_id): Path<Uuid>,
    Json(fields): Json<PostReactionFields>,
) -> Result<(StatusCode, Json<PostReaction>), ApiError> {
    let reaction = posts_reactions::create(
        &deployment,
        &user,
        post_id,
        fields.community_id,
        &fields.reaction,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(reaction)))
}

pub async fn delete(
    State(deployment): State<Deployment>,
    CurrentUser(user): CurrentUser,
    Path((_post_id, id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    posts_reactions::delete(&deployment, &user, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
