//! What every route shares: the bearer token, API paths with no route, and the pages.

use super::*;
use crate::tests::app::test_router_with_a_post;
use crate::user_auth::TOKEN_COOKIE;

#[tokio::test]
async fn a_bearer_token_names_the_user_and_an_unknown_one_is_401() {
    let (router, post) = test_router_with_a_post().await;
    let (status, body) = send_as(
        &router.router,
        Some("nope"),
        Method::GET,
        "/api/posts",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        body,
        json!({ "error": "The server did not accept this token" })
    );

    let matched = code_matched(&router, "bob@example.com").await;
    let (status, body) = send_as(
        &router.router,
        None,
        Method::POST,
        "/api/accounts/sign-in/confirm",
        Some(json!({ "pending": matched["pending"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "signed up");
    let token = body["token"].as_str().unwrap();
    let (_, communities) = send_as(
        &router.router,
        Some(token),
        Method::GET,
        "/api/communities?limit=500",
        None,
    )
    .await;
    let community_id = communities["rows"][0]["community"]["id"].clone();
    let (status, created) = send_as(
        &router.router,
        Some(token),
        Method::POST,
        "/api/posts",
        Some(json!({ "body": "bob's", "community_ids": [community_id] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(created["user_id"], body["user"]["id"]);
    let bobs_path = format!("/api/posts?community_id={}", community_id.as_str().unwrap());
    let (_, bobs) = send_as(&router.router, Some(token), Method::GET, &bobs_path, None).await;
    assert_eq!(bobs["rows"][0]["post"], created);
    let alices_path = format!(
        "/api/posts?community_id={}",
        post["communities"][0]["id"].as_str().unwrap()
    );
    let (_, alices) = get(&router, &alices_path).await;
    assert_eq!(
        alices["rows"],
        json!([post]),
        "alice does not see bob's post"
    );
}

#[tokio::test]
async fn api_path_without_a_route_is_a_json_404_not_the_pages() {
    let router = test_router().await;
    let (status, body) = get(&router, "/api/no-such-thing").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        body,
        json!({ "error": "The server has no API route GET /api/no-such-thing" })
    );
    let (status, _) = send(&router, Method::POST, "/api", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, body) = get(&router, "/posts").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!("<html>pages</html>"),
        "a page path is still a page"
    );
}

#[tokio::test]
async fn pages_answer_any_path_with_index_html() {
    let router = test_router().await;
    for path in ["/home", "/posts/new"] {
        let (status, body) = get(&router, path).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, json!("<html>pages</html>"));
    }
}

#[tokio::test]
async fn public_pages_answer_at_their_file_names() {
    let router = test_router().await;
    let cookie = format!("token={}", router.token);
    for cookie in [None, Some(cookie.as_str())] {
        for (path, page) in [
            ("/", "public home"),
            ("/about", "public about"),
            ("/terms", "public terms"),
            ("/privacy", "public privacy"),
            ("/es", "public home es"),
            ("/es/about", "public about es"),
        ] {
            let (status, _headers, body) =
                send_with(&router.router, None, cookie, Method::GET, path, None).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(body, json!(format!("<html>{page}</html>")));
        }
    }
}

#[tokio::test]
async fn setup_guide_answers_signed_in_or_not() {
    let router = test_router().await;
    let path = "/api/setup-guide?moment=app_opened&skipped=welcome";
    let (status, body) = send_as(&router.router, None, Method::GET, path, None).await;
    assert_eq!(status, StatusCode::OK);
    let empty = json!({ "shown": false, "steps": [], "required_pending": [] });
    assert_eq!(body, empty, "the template has no steps");

    let cookie = format!("{TOKEN_COOKIE}={}", router.token);
    let (status, _, body) = send_with(
        &router.router,
        None,
        Some(&cookie),
        Method::GET,
        "/api/setup-guide?moment=signed_in",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, empty);

    let (status, _) = send_as(
        &router.router,
        None,
        Method::GET,
        "/api/setup-guide?moment=sometime",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
