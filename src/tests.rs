use super::*;

#[test]
fn transport_errors_explain_network_policy_without_leaking_queries() {
    let NodeError::Execution(message) = request_error("plugin HTTP request failed") else {
        panic!()
    };
    assert!(message.contains("Network access"));
    let NodeError::Execution(message) = request_error("failed: /api/documents/?query=confidential")
    else {
        panic!()
    };
    assert!(!message.contains("confidential"));
}

fn configured(mut config: Value) -> Value {
    config["credential"] = json!({"origin":"https://paperless.example.com"});
    config
}

#[test]
fn several_inputs_make_one_get_and_emit_only_ordered_search_hits() {
    let expected = json!([
        {"id":42,"tags":[2,4],"content":"OCR text","__search_hit__":{"rank":0}},
        {"id":3,"tags":[],"__search_hit__":{"rank":1}}
    ]);
    for permissions in [false, true] {
        let ctx = Context {
            node_id: "read".into(),
            run_id: "fixture".into(),
            run_input: "{}".into(),
            config: configured(json!({
                "operation":"search","query":"title:invoice","fullPermissions":permissions
            }))
            .to_string(),
            inputs: vec![PortItems {
                port: "main".into(),
                items: json!([{"id":11},{"id":12},{"id":13}]).to_string(),
            }],
            resumed: false,
        };
        let mut calls = 0;
        let result = execute_with(&ctx, |req| {
            calls += 1;
            assert_eq!(req.method, "GET");
            assert_eq!(req.url.ends_with("&full_perms=true"), permissions);
            Ok(HttpResponse {
                status: 200,
                headers: vec![("x-trace".into(), "transport".into())],
                body: include_bytes!("../fixtures/search.json").to_vec(),
            })
        })
        .unwrap();
        assert_eq!(calls, 1);
        let NodeResult::Output(ports) = result else {
            panic!("expected output")
        };
        assert_eq!(ports.len(), 1);
        assert_eq!(ports[0].port, "main");
        let items: Value = serde_json::from_str(&ports[0].items).unwrap();
        assert_eq!(items, expected);
    }
}

#[test]
fn full_permissions_works_with_and_without_existing_parameters() {
    for (mut config, expected) in [
        (
            json!({"operation":"get","documentId":42}),
            "42/?full_perms=true",
        ),
        (
            json!({"operation":"getMany"}),
            "?page=1&page_size=25&full_perms=true",
        ),
        (
            json!({"operation":"search","query":"a&b"}),
            "?page=1&page_size=25&query=a%26b&full_perms=true",
        ),
    ] {
        config["fullPermissions"] = json!(true);
        let (req, _) = request(&configured(config.clone())).unwrap();
        assert_eq!(
            req.url,
            format!("https://paperless.example.com/api/documents/{expected}")
        );
        config["fullPermissions"] = json!(false);
        let (req, _) = request(&configured(config)).unwrap();
        assert!(!req.url.contains("full_perms"));
    }
}

#[test]
fn default_list_flattens_one_page_in_order() {
    let (req, shape) = request(&configured(json!({}))).unwrap();
    assert_eq!(
        req.url,
        "https://paperless.example.com/api/documents/?page=1&page_size=25"
    );
    assert_eq!(req.method, "GET");
    assert!(req.body.is_none());
    assert_eq!(req.headers, [("accept".into(), "application/json".into())]);
    let result = documents(shape, 200, include_bytes!("../fixtures/page.json")).unwrap();
    assert_eq!(
        result,
        json!([{"id":42,"tags":[2,4]},{"id":3,"content":"OCR text"}])
    );
}

#[test]
fn search_encodes_the_whole_query_and_allows_an_empty_page() {
    let (req, shape) = request(&configured(json!({
        "operation":"search","page":2,"pageSize":5,"query":"title:Öl & gas+#","documentId":0
    })))
    .unwrap();
    assert_eq!(
        req.url,
        "https://paperless.example.com/api/documents/?page=2&page_size=5&query=title%3A%C3%96l%20%26%20gas%2B%23"
    );
    assert_eq!(
        documents(shape, 200, br#"{"results":[]}"#).unwrap(),
        json!([])
    );
}

#[test]
fn get_ignores_hidden_pagination_and_returns_one_item() {
    let (req, shape) = request(&configured(
        json!({"operation":"get","documentId":42.0,"page":0}),
    ))
    .unwrap();
    assert_eq!(req.url, "https://paperless.example.com/api/documents/42/");
    assert_eq!(
        documents(
            shape,
            200,
            br#"{"id":42,"tags":[1,2],"content":"OCR text"}"#
        )
        .unwrap(),
        json!([{"id":42,"tags":[1,2],"content":"OCR text"}])
    );
}

#[test]
fn invalid_config_never_produces_a_request() {
    for config in [
        json!({"page":0}),
        json!({"pageSize":0}),
        json!({"pageSize":1.5}),
        json!({"operation":"search","query":"ok","pageSize":-1}),
        json!({"operation":"search","query":"ok","pageSize":"25"}),
        json!({"pageSize":4294967296_u64}),
        json!({"operation":"get"}),
        json!({"operation":"search","query":" "}),
        json!({"operation":"delete"}),
    ] {
        assert!(matches!(
            request(&configured(config)),
            Err(NodeError::Config(_))
        ));
    }
    for origin in [
        "http://example.com",
        "https://example.com/api",
        "https://x@y",
    ] {
        assert!(request(&json!({"credential":{"origin":origin}})).is_err());
    }
}

#[test]
fn malformed_results_and_missing_ids_fail_the_whole_response() {
    for body in [
        "<html>",
        "{}",
        r#"{"results":[null]}"#,
        r#"{"results":{}}"#,
        r#"{"results":[{"id":42},{"title":"missing ID"}]}"#,
    ] {
        assert!(documents(Shape::Page, 200, body.as_bytes()).is_err());
    }
    assert!(documents(Shape::Single, 200, br#"{"title":"missing ID"}"#).is_err());
}

#[test]
fn http_errors_report_status_without_private_details() {
    for (status, reason) in [
        (401, "authentication failed"),
        (403, "access denied"),
        (429, "rate limit exceeded"),
    ] {
        let Err(NodeError::Execution(message)) =
            documents(Shape::Single, status, b"private details")
        else {
            panic!("expected execution error")
        };
        assert_eq!(message, format!("Paperless-ngx {reason} (HTTP {status})"));
    }
}
