//! The app's routes: communities, the current user and community, and the sync;
//! reviews, traces and sessions in `host`.

use app_core::data::app_feeds_viewed::Feed;
use app_core::updates::Update;

use super::*;
use app_core::sync::test_notes;

mod host;

#[tokio::test]
async fn current_user_is_the_tokens_user_and_nobody_without_one() {
    let router = test_router().await;
    let (status, body) = get(&router, "/api/users/current").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["email"], json!("alice@example.com"));

    let (status, body) = send_as(
        &router.router,
        None,
        Method::GET,
        "/api/users/current",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body, json!({ "error": "Sign in first" }));
    let (status, _) = send_as(&router.router, None, Method::GET, "/api/communities", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn avatars_upload_then_update_with_field_errors_as_json() {
    let router = test_router().await;
    let wrong = json!({ "content_type": "text/html", "size": 0 });
    let (status, body) = send(
        &router,
        Method::POST,
        "/api/users/current/avatar/uploads",
        Some(wrong),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        body["errors"],
        json!({
            "content_type": ["must be a PNG, JPEG, GIF or WebP picture"],
            "size": ["is empty"],
        })
    );

    let png = b"\x89PNG\r\n\x1a\nthe rest".to_vec();
    let picked = json!({ "content_type": "image/png", "size": png.len() });
    let (status, upload) = send(
        &router,
        Method::POST,
        "/api/users/current/avatar/uploads",
        Some(picked),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let key = upload["key"].as_str().expect("a key").to_string();
    assert_eq!(upload["content_type"], json!("image/png"));

    router.storage.put(&key, png).await.expect("the upload");
    let (status, user) = send(
        &router,
        Method::PUT,
        "/api/users/current/avatar",
        Some(json!({ "key": key })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(user["avatar_url"], json!(format!("memory:///{key}")));
    let (_, me) = get(&router, "/api/users/current").await;
    assert_eq!(me["avatar_url"], user["avatar_url"]);
}

#[tokio::test]
async fn communities_create_join_and_leave() {
    let router = test_router().await;
    let (status, community) = send(
        &router,
        Method::POST,
        "/api/communities",
        Some(json!({ "name": "Gardening" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let community_id = community["id"].as_str().unwrap().to_string();

    let (status, listed) = get(&router, "/api/communities?limit=500").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed["rows"][0]["community"], community);
    assert_eq!(listed["rows"][0]["membership"]["role"], json!("admin"));
    assert!(
        listed["permitted_ids"]["update"]
            .as_array()
            .unwrap()
            .contains(&community["id"]),
        "its admin renames it"
    );


    let path = format!("/api/communities/{community_id}/membership");
    let (status, _) = send(&router, Method::DELETE, &path, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, listed) = get(&router, "/api/communities?limit=500").await;
    assert_eq!(listed["rows"][0]["membership"], Value::Null);

    let (status, membership) = send(&router, Method::POST, &path, None).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(membership["community_id"], json!(community_id));

    let (status, _) = send(
        &router,
        Method::POST,
        "/api/sync/backfill",
        Some(json!({ "grant": { "kind": "membership", "community_id": community_id } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &router,
        Method::POST,
        "/api/sync/backfill",
        Some(json!({ "grant": { "kind": "membership", "community_id": MISSING_ID } })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn current_community_settles_on_the_first_and_keeps_a_choice_in_its_cookie() {
    let router = test_router().await;
    let token = Some(router.token.as_str());
    let (status, _, personal) = send_with(
        &router.router,
        token,
        None,
        Method::GET,
        "/api/communities/current",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(personal["name"], json!("Personal"), "her sign-up's");

    let (_, weeding) = send(
        &router,
        Method::POST,
        "/api/communities",
        Some(json!({ "name": "Weeding" })),
    )
    .await;
    let (_, baking) = send(
        &router,
        Method::POST,
        "/api/communities",
        Some(json!({ "name": "Baking" })),
    )
    .await;
    let (_, headers, first) = send_with(
        &router.router,
        token,
        None,
        Method::GET,
        "/api/communities/current",
        None,
    )
    .await;
    assert_eq!(first, baking, "the first by name");
    let set = headers[header::SET_COOKIE].to_str().unwrap();
    assert!(set.starts_with(&format!(
        "current_community_id={}",
        baking["id"].as_str().unwrap()
    )));

    let (status, headers, chosen) = send_with(
        &router.router,
        token,
        None,
        Method::PUT,
        "/api/communities/current",
        Some(json!({ "community_id": weeding["id"] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(chosen, weeding);
    let cookie = headers[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    let (_, headers, kept) = send_with(
        &router.router,
        token,
        Some(&cookie),
        Method::GET,
        "/api/communities/current",
        None,
    )
    .await;
    assert_eq!(kept, weeding);
    assert!(
        headers.get(header::SET_COOKIE).is_none(),
        "nothing to store"
    );

    let (status, _, _) = send_with(
        &router.router,
        token,
        None,
        Method::PUT,
        "/api/communities/current",
        Some(json!({ "community_id": MISSING_ID })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn communities_show_update_and_delete() {
    let router = test_router().await;
    let (_, community) = send(
        &router,
        Method::POST,
        "/api/communities",
        Some(json!({ "name": "Gardening" })),
    )
    .await;
    let path = format!("/api/communities/{}", community["id"].as_str().unwrap());

    let (status, shown) = get(&router, &path).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(shown["row"]["community"], community);
    assert_eq!(shown["row"]["membership"]["role"], json!("admin"));
    assert_eq!(
        shown["permitted_ids"],
        json!({
            "update": [community["id"]],
            "delete": [community["id"]],
            "invite": [community["id"]],
            "join_requests_list": [community["id"]],
            "join_requests_update": [community["id"]],
        })
    );

    let (status, updated) = send(
        &router,
        Method::PUT,
        &path,
        Some(json!({ "name": "Weeding" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["name"], json!("Weeding"));
    let (status, body) = send(&router, Method::PUT, &path, Some(json!({ "name": " " }))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["errors"], json!({ "name": ["is blank"] }));

    let (status, body) = send(
        &router,
        Method::PUT,
        &format!("{path}/settings"),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["settings"],
        json!({ "reactions_emojis": null, "reactions_file_ids": [] }),
        "each key with its default"
    );
    let (status, body) = send(
        &router,
        Method::PUT,
        &format!("{path}/settings"),
        Some(json!({ "nope": true })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["errors"], json!({ "settings": ["has no key nope"] }));

    let (status, _) = send(&router, Method::DELETE, &path, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = get(&router, &path).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, listed) = get(&router, "/api/communities?limit=500").await;
    assert_eq!(
        listed["rows"].as_array().unwrap().len(),
        1,
        "her sign-up's is left"
    );
    assert_eq!(listed["rows"][0]["community"]["name"], json!("Personal"));
    let (status, _) = get(&router, &format!("/api/communities/{MISSING_ID}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn sync_push_applies_an_event_and_pull_returns_the_row() {
    let router = test_router().await;
    let alice = app_core::app::users::get_by_token(&router.deployment, &router.token)
        .await
        .expect("alice");
    let note = test_notes::create(&router.deployment, &alice, "the first note", None)
        .await
        .expect("a note");
    let event = json!({
        "id": "01900000-0000-7000-8000-000000000001",
        "table": test_notes::TABLE,
        "row_id": note.id,
        "type": "update",
        "base_version": 1,
        "base": { "body": "the first note" },
        "changes": { "body": "pushed" },
        "made_at": "2026-11-08T10:00:00Z"
    });
    let (status, body) = send(
        &router,
        Method::POST,
        "/api/sync/push",
        Some(json!({ "events": [event] })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["events"][0]["status"], json!("applied"));
    assert_eq!(body["events"][0]["version"], json!(2));
    assert_eq!(body["events"][0]["server"]["row"]["body"], json!("pushed"));

    let (status, body) = send(&router, Method::POST, "/api/sync/pull", Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    let tables: Vec<&str> = body["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["table"].as_str().unwrap())
        .collect();
    assert_eq!(
        tables,
        [
            "app_users",
            "app_communities",
            "app_users_communities",
            test_notes::TABLE
        ],
        "her row, her sign-up's community and the note"
    );
    assert_eq!(body["rows"][3]["row"]["body"], json!("pushed"));
    assert_eq!(body["next"], Value::Null);
    assert_eq!(body["resync"], json!(false));
    assert!(body["cursor"]["global_sync_version"].is_string());
}

#[tokio::test]
async fn sync_push_takes_a_request_up_to_the_most_a_device_sends_and_no_larger() {
    let router = test_router().await;
    let event = |body: String| {
        json!({
            "id": uuid::Uuid::now_v7(),
            "table": test_notes::TABLE,
            "row_id": uuid::Uuid::now_v7(),
            "type": "create",
            "base_version": 0,
            "base": {},
            "changes": { "body": body },
            "made_at": "2026-11-08T10:00:00Z"
        })
    };
    let longest = "a".repeat(test_notes::MAX_BODY_LENGTH);
    let four_megabytes: Vec<Value> = (0..400).map(|_| event(longest.clone())).collect();
    let (status, body) = send(
        &router,
        Method::POST,
        "/api/sync/push",
        Some(json!({ "events": four_megabytes })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "over the 2 MB of the other routes");
    assert_eq!(body["events"].as_array().expect("answers").len(), 400);

    let over = "a".repeat(app_core::sync::MAX_PUSH_BYTES);
    let (status, _) = send(
        &router,
        Method::POST,
        "/api/sync/push",
        Some(json!({ "events": [event(over.clone())] })),
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    let (status, _) = send(
        &router,
        Method::POST,
        "/api/communities",
        Some(json!({ "name": over })),
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "2 MB elsewhere");
}

#[tokio::test]
async fn sync_push_rejects_a_malformed_request() {
    let router = test_router().await;
    let (status, _) = send(
        &router,
        Method::POST,
        "/api/sync/push",
        Some(json!({ "events": [{ "id": "x" }] })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn current_user_get_shows_their_email_permissions_and_entitlements() {
    let router = test_router().await;
    let (status, me) = get(&router, "/api/users/current").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["name"], json!("alice"));
    assert_eq!(me["email"], json!("alice@example.com"));
    assert_eq!(me["permissions"], json!([]), "no user roles");
    assert_eq!(
        me["entitlements"],
        json!({ "features": [], "limits": {} }),
        "the template's grants give nothing"
    );
}

#[tokio::test]
async fn current_user_update_changes_their_name() {
    let router = test_router().await;
    let (status, me) = send(
        &router,
        Method::PUT,
        "/api/users/current",
        Some(json!({ "name": " Alice B " })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(me["name"], json!("Alice B"));
    assert_eq!(me["email"], json!("alice@example.com"));
    let (_, me) = get(&router, "/api/users/current").await;
    assert_eq!(me["name"], json!("Alice B"));

    let (status, _) = send(
        &router,
        Method::PUT,
        "/api/users/current",
        Some(json!({ "name": " " })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn memberships_update_keeps_the_last_admin_and_refuses_an_unknown_role() {
    let router = test_router().await;
    let (_, community) = send(
        &router,
        Method::POST,
        "/api/communities",
        Some(json!({ "name": "Gardening" })),
    )
    .await;
    let (_, shown) = get(
        &router,
        &format!("/api/communities/{}", community["id"].as_str().unwrap()),
    )
    .await;
    let path = format!(
        "/api/memberships/{}",
        shown["row"]["membership"]["id"].as_str().unwrap()
    );

    let (status, body) = send(
        &router,
        Method::PUT,
        &path,
        Some(json!({ "role": "member" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        body,
        json!({ "error": "The community needs another admin first" })
    );
    let (status, _) = send(
        &router,
        Method::PUT,
        &path,
        Some(json!({ "role": "owner" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, kept) = send(
        &router,
        Method::PUT,
        &path,
        Some(json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(kept["role"], json!("admin"));
}

#[tokio::test]
async fn invites_create_mails_a_link_whose_code_joins_a_private_community() {
    let router = test_router().await;
    let (status, community) = send(
        &router,
        Method::POST,
        "/api/communities",
        Some(json!({ "name": "Hidden", "visibility": "private", "join_policy": "invite" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let community_id = community["id"].as_str().unwrap();
    let bob = signed_up(&router.deployment, &router.mailer, "bob@example.com").await;
    let (status, invite) = send(
        &router,
        Method::POST,
        &format!("/api/communities/{community_id}/invites"),
        Some(json!({ "email": "bob@example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{invite}");
    assert!(
        invite.get("code_hash").is_none(),
        "the hash stays on the server"
    );

    let mail = router
        .mailer
        .last_sent_to("bob@example.com")
        .expect("mailed");
    let start = mail.text.find("/invites/").expect("a link") + "/invites/".len();
    let code: String = mail.text[start..]
        .chars()
        .take_while(char::is_ascii_hexdigit)
        .collect();
    let (status, listed) = send_as(
        &router.router,
        Some(&bob.token),
        Method::GET,
        "/api/invites",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed[0]["community"]["name"], json!("Hidden"));
    let (status, shown) = send_as(
        &router.router,
        Some(&bob.token),
        Method::GET,
        &format!("/api/invites/codes/{code}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(shown["created_by"]["name"], json!("alice"));
    let (status, membership) = send_as(
        &router.router,
        Some(&bob.token),
        Method::POST,
        &format!("/api/invites/codes/{code}/accept"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{membership}");
    assert_eq!(membership["community_id"], json!(community_id));
    let (_, listed) = send_as(
        &router.router,
        Some(&bob.token),
        Method::GET,
        "/api/invites",
        None,
    )
    .await;
    assert_eq!(listed, json!([]));
}

#[tokio::test]
async fn invites_create_past_a_limit_is_429() {
    let router = test_router().await;
    let (_, community) = send(
        &router,
        Method::POST,
        "/api/communities",
        Some(json!({ "name": "Hidden", "visibility": "private", "join_policy": "invite" })),
    )
    .await;
    let path = format!(
        "/api/communities/{}/invites",
        community["id"].as_str().unwrap()
    );
    let body = json!({ "email": "bob@example.com" });
    for _ in 0..app_core::limits::action("invites_per_email").max {
        let (status, _) = send(&router, Method::POST, &path, Some(body.clone())).await;
        assert_eq!(status, StatusCode::CREATED);
    }
    let (status, refused) = send(&router, Method::POST, &path, Some(body)).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{refused}");
    assert!(
        refused["error"]
            .as_str()
            .unwrap()
            .contains("Try again later")
    );
}

#[tokio::test]
async fn join_requests_create_and_approve_make_a_member() {
    let router = test_router().await;
    let (status, community) = send(
        &router,
        Method::POST,
        "/api/communities",
        Some(json!({ "name": "Asking", "join_policy": "request" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let community_id = community["id"].as_str().unwrap();
    let bob = signed_up(&router.deployment, &router.mailer, "bob@example.com").await;
    let (status, refused) = send_as(
        &router.router,
        Some(&bob.token),
        Method::POST,
        &format!("/api/communities/{community_id}/membership"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    let (status, request) = send_as(
        &router.router,
        Some(&bob.token),
        Method::POST,
        &format!("/api/communities/{community_id}/join-requests"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{request}");
    let (status, waiting) = get(
        &router,
        &format!("/api/communities/{community_id}/join-requests"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(waiting[0]["user"]["name"], json!("bob"));

    let request_id = request["id"].as_str().unwrap();
    let (status, membership) = send(
        &router,
        Method::POST,
        &format!("/api/join-requests/{request_id}/approve"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{membership}");
    assert_eq!(membership["community_id"], json!(community_id));
    let (_, mine) = send_as(
        &router.router,
        Some(&bob.token),
        Method::GET,
        "/api/join-requests",
        None,
    )
    .await;
    assert_eq!(mine, json!([]));
}

#[tokio::test]
async fn communities_list_searches_by_name_and_membership_a_page_at_a_time() {
    let router = test_router().await;
    for name in ["Gardening", "Garden Share", "Chess"] {
        let (status, _) = send(
            &router,
            Method::POST,
            "/api/communities",
            Some(json!({ "name": name })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
    }
    let (status, found) = get(&router, "/api/communities?name=GARD&limit=1").await;
    assert_eq!(status, StatusCode::OK, "{found}");
    assert_eq!(found["total"], json!(2));
    assert_eq!(found["rows"][0]["community"]["name"], json!("Garden Share"));
    assert!(found["permitted_ids"]["update"].is_array());

    let (_, mine) = get(&router, "/api/communities?membership=mine&limit=10").await;
    assert_eq!(mine["total"], json!(4), "the three and Personal");
    let (status, _) = get(&router, "/api/communities?limit=501").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

/// The stream of updates opened with the token, its status and its body
/// as it comes.
async fn updates_opened(router: &TestRouter, token: Option<&str>) -> (StatusCode, Body) {
    let mut request = Request::builder().uri("/api/users/current/updates");
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let request = request.body(Body::empty()).expect("a request");
    let response = router
        .router
        .clone()
        .oneshot(request)
        .await
        .expect("a response");
    assert!(
        response.status() != StatusCode::OK
            || response.headers()[header::CONTENT_TYPE] == "text/event-stream",
        "server-sent events"
    );
    (response.status(), response.into_body())
}

/// The next piece of the stream; none once it has ended.
async fn updates_next(body: &mut Body) -> Option<String> {
    let frame = tokio::time::timeout(std::time::Duration::from_secs(5), body.frame())
        .await
        .expect("a piece of the stream in time")?
        .expect("a frame");
    let data = frame.into_data().expect("data");
    Some(String::from_utf8_lossy(&data).into_owned())
}

#[tokio::test]
async fn updates_stream_sends_each_update_of_its_user_as_json() {
    let router = test_router().await;
    let alice = app_core::app::users::get_by_token(&router.deployment, &router.token)
        .await
        .expect("alice");
    let (status, mut body) = updates_opened(&router, Some(&router.token)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(router.updates.count_of_user(alice.id), 1, "open");

    router.updates.send(alice.id, Update::Sync);
    assert_eq!(
        updates_next(&mut body).await.as_deref(),
        Some("data: {\"kind\":\"sync\"}\n\n")
    );
    router.updates.send(
        alice.id,
        Update::Notification {
            feed: Feed::Personal,
        },
    );
    assert_eq!(
        updates_next(&mut body).await.as_deref(),
        Some("data: {\"kind\":\"notification\",\"feed\":\"personal\"}\n\n")
    );

    drop(body);
    assert_eq!(router.updates.count_of_user(alice.id), 0, "closed with it");
}

#[tokio::test]
async fn updates_stream_needs_a_signed_in_user() {
    let router = test_router().await;
    let (status, _) = updates_opened(&router, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = updates_opened(&router, Some("not-a-token")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn updates_stream_ends_when_its_user_signs_out() {
    let router = test_router().await;
    let (_, mut body) = updates_opened(&router, Some(&router.token)).await;

    let (status, _) = send(&router, Method::DELETE, "/api/accounts/sign-out", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(updates_next(&mut body).await, None, "ended");
}
