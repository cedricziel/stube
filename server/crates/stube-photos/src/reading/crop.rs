//! The picture of one face, cut from the preview of its photo when somebody asks for it
//! (photo-intelligence design D11). Nothing is stored.

use std::io::Cursor;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderValue, Method, header};
use axum::response::{IntoResponse as _, Response};
use axum::routing::get;
use bytes::Bytes;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use serde::Deserialize;
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::openapi::Content;
use stube_sdk::openapi::openapi::path::{Operation, OperationBuilder};
use stube_sdk::openapi::openapi::response::Response as ApiResponse;
use stube_sdk::principal::PrincipalKind;
use stube_sdk::route::{RouteMeta, RouteSpec, ScopeLevel};
use stube_sdk::scope::TxScope;
use stube_sdk::{
    CoreProblem, ETag, FieldError, IfNoneMatch, IfNoneMatchFailed, ModuleCtx, Principal, Problem,
};
use tokio::sync::Semaphore;
use uuid::Uuid;

use super::people_api::{faces_are_on, gate, id_parameter, typed_parameter};
use crate::http::{binary, problem_response};
use crate::intelligence::PhotosStore;

const SIZES: [u32; 2] = [160, 320];
/// How much of the picture around a face is shown with it.
const MARGIN: f32 = 1.3;
const QUALITY: u8 = 80;
/// Raise it when the same face gives another picture than before.
const VERSION: u32 = 1;
/// How many previews are decoded at a time: a page of people asks for many at once.
static DECODERS: Semaphore = Semaphore::const_new(2);

#[derive(Debug, Deserialize)]
struct SizeQuery {
    size: Option<u32>,
}

#[derive(sqlx::FromRow)]
struct FaceRow {
    asset: Uuid,
    place: Vec<f32>,
    preview: String,
}

pub(super) fn route(store: &PhotosStore) -> RouteSpec {
    let store = store.clone();
    let handler = move |State(_): State<ModuleCtx>,
                        principal: HouseholdPrincipal,
                        Path(id): Path<Uuid>,
                        Query(query): Query<SizeQuery>,
                        condition: IfNoneMatch| {
        let store = store.clone();
        async move { thumbnail(&store, &principal, id, query.size, &condition).await }
    };
    RouteSpec::new(
        1,
        Method::GET,
        "/faces/{id}/thumbnail",
        get(handler),
        operation(),
    )
    .with_meta(RouteMeta::rest(&Method::GET).with_scope(ScopeLevel::Read))
}

async fn thumbnail(
    store: &PhotosStore,
    principal: &Principal,
    face: Uuid,
    size: Option<u32>,
    condition: &IfNoneMatch,
) -> Result<Response, Problem> {
    let not_found = || Problem::core(CoreProblem::NotFound);
    if principal.kind() == PrincipalKind::Link {
        return Err(not_found());
    }
    let size = size.unwrap_or(SIZES[0]);
    if !SIZES.contains(&size) {
        let error = FieldError::new("/size", "must be 160 or 320");
        return Err(Problem::validation([error]));
    }
    let ctx = store.ctx()?;
    let scope = TxScope::from_principal(principal)?;
    if !faces_are_on(ctx, &scope).await? {
        return Err(not_found());
    }
    let mut tx = ctx.begin(&scope).await?;
    // A preview from after the face was found may show somebody else in its place.
    let row: Option<FaceRow> = sqlx::query_as(
        "SELECT f.asset_id AS asset, f.box AS place, d.blob_hash AS preview \
         FROM m_photos.ml_faces f \
         JOIN m_photos.assets a \
           ON a.household_id = f.household_id AND a.id = f.asset_id AND a.state = 'ready' \
         JOIN m_photos.derivatives d \
           ON d.household_id = f.household_id AND d.asset_id = f.asset_id \
          AND d.variant = 'preview' AND d.format = 'jpeg' \
         WHERE f.household_id = $1 AND f.id = $2 AND NOT EXISTS ( \
           SELECT FROM m_photos.ml_face_asset_state s \
           WHERE s.household_id = f.household_id AND s.asset_id = f.asset_id \
             AND s.asset_revision > f.asset_revision)",
    )
    .bind(tx.household())
    .bind(face)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    let row = row.ok_or_else(not_found)?;
    let mut tx = crate::assets::open_visible(ctx, &scope, principal, row.asset, false).await?;
    gate(ctx, &mut tx, principal, "view").await?;
    tx.commit().await?;
    let [x, y, width, height] = row.place[..] else {
        return Err(Problem::core(CoreProblem::Internal));
    };
    let place = [x, y, width, height];

    let tag = tag(&row.preview, place, size)?;
    let mut response = match condition.check(&tag) {
        Err(IfNoneMatchFailed::NotModified(response)) => response.into_response(),
        Err(IfNoneMatchFailed::PreconditionFailed(problem)) => return Err(problem),
        Ok(()) => {
            let turn = DECODERS
                .acquire()
                .await
                .map_err(|error| Problem::internal(&error))?;
            let preview = store.preview_at(&scope, row.asset, &row.preview).await?;
            let picture = tokio::task::spawn_blocking(move || {
                // Ends with the work, which goes on when the caller hangs up.
                let _turn = turn;
                cut(&preview, place, size)
            })
            .await
            .map_err(|error| Problem::internal(&error))?
            .map_err(|error| Problem::internal(&error))?;
            let jpeg = HeaderValue::from_static("image/jpeg");
            (tag, [(header::CONTENT_TYPE, jpeg)], picture).into_response()
        }
    };
    // Whoever loses access to the photo gets no answer at the next request.
    let checked = HeaderValue::from_static("private, no-cache");
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, checked);
    Ok(response)
}

/// Changes with the picture and with the place of the face in it.
fn tag(preview: &str, place: [f32; 4], size: u32) -> Result<ETag, Problem> {
    let [x, y, width, height] = place.map(f32::to_bits);
    ETag::new(format!(
        "{preview}-{x:08x}{y:08x}{width:08x}{height:08x}-{size}-{VERSION}"
    ))
    .ok_or_else(|| Problem::core(CoreProblem::Internal))
}

/// The square around a face in a picture of `width` and `height`: left, top and side. It
/// stays inside the picture, so a face at the edge is not in the middle.
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "sides of a preview are small, and `as` keeps what is out of range at the limit"
)]
fn square(width: u32, height: u32, [x, y, w, h]: [f32; 4]) -> (u32, u32, u32) {
    let (full_w, full_h) = (width as f32, height as f32);
    let side = (w * full_w).max(h * full_h) * MARGIN;
    let side = (side.round() as u32).clamp(1, width.min(height).max(1));
    let start = |middle: f32, full: u32| {
        let start = (middle - side as f32 / 2.0).round().max(0.0) as u32;
        start.min(full.saturating_sub(side))
    };
    let left = start((x + w / 2.0) * full_w, width);
    let top = start((y + h / 2.0) * full_h, height);
    (left, top, side)
}

fn cut(preview: &[u8], face: [f32; 4], size: u32) -> image::ImageResult<Bytes> {
    let picture = image::load_from_memory_with_format(preview, image::ImageFormat::Jpeg)?;
    let (left, top, edge) = square(picture.width(), picture.height(), face);
    let face = picture
        .crop_imm(left, top, edge, edge)
        .resize_exact(size, size, FilterType::Triangle)
        .into_rgb8();
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(Cursor::new(&mut jpeg), QUALITY).encode_image(&face)?;
    Ok(jpeg.into())
}

fn operation() -> Operation {
    let picture = ApiResponse::builder()
        .description("The face and a little around it, a square JPEG")
        .content("image/jpeg", Content::new(Some(binary())))
        .build();
    OperationBuilder::new()
        .operation_id(Some("getFaceThumbnail"))
        .tag("photos")
        .description(Some(
            "The picture of one face in a photo the caller sees. The `ETag` changes with it.",
        ))
        .parameter(id_parameter("The local UUID of the face"))
        .parameter(typed_parameter(
            "size",
            "The side in pixels, 160 (default) or 320",
            stube_sdk::openapi::openapi::schema::Type::Integer,
        ))
        .response("200", picture)
        .response("304", ApiResponse::new("The caller has this picture"))
        .response("400", problem_response("`validation`: another size"))
        .response("403", problem_response("`forbidden`: guests see no faces"))
        .response(
            "404",
            problem_response(
                "`not-found`: the caller sees no such face, faces are not recognised, or the \
                 photo changed and its faces are not found again yet",
            ),
        )
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_square_stays_inside_the_picture() {
        // In the middle, wider than high: 200 pixels and the margin.
        assert_eq!(square(1000, 500, [0.4, 0.4, 0.2, 0.2]), (370, 120, 260));
        // At the edges it moves, and a face as large as the picture takes the shorter side.
        assert_eq!(square(1000, 500, [0.0, 0.0, 0.1, 0.2]), (0, 0, 130));
        assert_eq!(square(1000, 500, [0.9, 0.8, 0.1, 0.2]), (870, 370, 130));
        assert_eq!(square(1000, 500, [0.0, 0.0, 1.0, 1.0]), (250, 0, 500));
        // The numbers of a broken row do not break the server.
        assert_eq!(square(4, 4, [f32::NAN, 9.0, 0.0, -1.0]), (0, 3, 1));
    }
}
