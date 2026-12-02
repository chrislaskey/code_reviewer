//! The ops app's routes, for staff only.

use super::*;

#[tokio::test]
async fn ops_is_a_404_to_anyone_who_is_not_staff() {
    let router = test_router().await;
    let cookie = format!("token={}", router.token);
    let (_, missing) = get(&router, "/api/nothing-here").await;
    for path in ["/api/ops/current-staff", "/api/ops/nothing-here"] {
        let (status, _) = send_as(&router.router, None, Method::GET, path, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}, nobody signed in");
        let (status, body) = get(&router, path).await;
        assert_eq!(
            status,
            StatusCode::NOT_FOUND,
            "{path}, signed in, not staff"
        );
        assert_eq!(
            body["error"].as_str().map(|error| error.replace(path, "")),
            missing["error"]
                .as_str()
                .map(|error| error.replace("/api/nothing-here", "")),
            "the same answer as a path with no route"
        );
    }
    for path in ["/ops", "/ops/users", "/ops/assets/ops.js"] {
        for cookie in [None, Some(cookie.as_str())] {
            let (status, _headers, body) =
                send_with(&router.router, None, cookie, Method::GET, path, None).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
            assert_eq!(body, Value::Null, "{path}");
        }
    }
}

#[tokio::test]
async fn ops_answers_staff_with_its_api_its_pages_and_its_files() {
    let router = test_router().await;
    let role = app_core::accounts::user_roles::create(
        &router.deployment,
        "alice@example.com",
        "ops_staff",
    )
    .await
    .expect("alice is staff");
    let (status, body) = get(&router, "/api/ops/current-staff").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["user_id"], json!(role.user_id));
    // Only the ops permissions: an app's examples add their own to the role
    let ops_permissions: Vec<&Value> = body["permissions"]
        .as_array()
        .expect("permissions are a list")
        .iter()
        .filter(|permission| {
            permission
                .as_str()
                .is_some_and(|name| name.starts_with("ops:"))
        })
        .collect();
    assert_eq!(
        ops_permissions,
        [
            "ops:app:get",
            "ops:notifications:list:all",
            "ops:suspensions:create:all",
            "ops:suspensions:list:all",
            "ops:suspensions:update:all"
        ]
    );
    let (_, me) = get(&router, "/api/users/current").await;
    assert_eq!(me["permissions"], body["permissions"]);

    let cookie = format!("token={}", router.token);
    for (path, answer) in [
        ("/ops", "<html>ops</html>"),
        ("/ops/users", "<html>ops</html>"),
        ("/ops/assets/ops.js", "ops script"),
    ] {
        let (status, _headers, body) =
            send_with(&router.router, None, Some(&cookie), Method::GET, path, None).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert_eq!(body, json!(answer), "{path}");
    }
}

#[tokio::test]
async fn ops_suspends_and_unsuspends_and_lists_the_notifications_log() {
    let router = test_router().await;
    let role = app_core::accounts::user_roles::create(
        &router.deployment,
        "alice@example.com",
        "ops_staff",
    )
    .await
    .expect("alice is staff");
    let bob = signed_up(&router.deployment, &router.mailer, "bob@example.com").await;
    let (status, body) = send(
        &router,
        Method::POST,
        "/api/ops/suspensions",
        Some(json!({ "email": "bob@example.com", "reason": "nonsense" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let (status, suspension) = send(
        &router,
        Method::POST,
        "/api/ops/suspensions",
        Some(json!({ "email": "bob@example.com", "reason": "spam", "notes": "links" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{suspension}");
    assert_eq!(suspension["created_by_id"], json!(role.user_id));
    let (status, _) = send_as(
        &router.router,
        Some(&bob.token),
        Method::GET,
        "/api/users/current",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "signed out");
    let (status, listed) = get(&router, "/api/ops/suspensions?email=bob@example.com").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed.as_array().map(Vec::len), Some(1));

    let (status, ended) = send(
        &router,
        Method::POST,
        "/api/ops/suspensions/end",
        Some(json!({ "email": "bob@example.com", "notes": "fixed" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{ended}");
    assert!(ended["ended_at"].is_string());
    let (status, _) = send(
        &router,
        Method::POST,
        "/api/ops/suspensions/end",
        Some(json!({ "email": "bob@example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "nothing live");

    let (status, body) = send(
        &router,
        Method::POST,
        "/api/ops/suspensions/delete-account-and-block-email",
        Some(json!({ "email": "bob@example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "not suspended: {body}");
    send(
        &router,
        Method::POST,
        "/api/ops/suspensions",
        Some(json!({ "email": "bob@example.com", "reason": "spam" })),
    )
    .await;
    let (status, blocked) = send(
        &router,
        Method::POST,
        "/api/ops/suspensions/delete-account-and-block-email",
        Some(json!({ "email": "bob@example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{blocked}");
    assert_eq!(blocked["account_deleted_by_id"], json!(role.user_id));
    assert!(
        blocked["ended_at"].is_null(),
        "live, so the email stays blocked"
    );

    let (status, logged) = get(&router, "/api/ops/notifications?recipient=bob@example.com").await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        logged.as_array().is_some_and(|rows| !rows.is_empty()),
        "bob's sign-in code is in the log"
    );
}
