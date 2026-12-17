use super::*;

#[test]
fn transport_errors_explain_network_policy_without_leaking_queries() {
    let NodeError::Execution(message) = request_error("plugin HTTP request failed") else {
        panic!()
    };
    assert!(message.contains("private LAN addresses are blocked"));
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
fn search_encodes_the_whole_query_and_keeps_hit_metadata() {
    let (req, shape) = request(&configured(json!({
        "operation":"search","page":2,"pageSize":5,"query":"title:Öl & gas+#","documentId":0
    })))
    .unwrap();
    assert_eq!(
        req.url,
        "https://paperless.example.com/api/documents/?page=2&page_size=5&query=title%3A%C3%96l%20%26%20gas%2B%23"
    );
    let result = documents(
        shape,
        200,
        br#"{"results":[{"id":1,"__search_hit__":{"rank":0}}]}"#,
    )
    .unwrap();
    assert_eq!(result[0]["__search_hit__"]["rank"], 0);
    assert_eq!(
        documents(Shape::Page, 200, br#"{"results":[]}"#).unwrap(),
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
        documents(shape, 200, br#"{"id":42,"title":"Test"}"#).unwrap(),
        json!([{"id":42,"title":"Test"}])
    );
}

#[test]
fn invalid_config_never_produces_a_request() {
    for config in [
        json!({"page":0}),
        json!({"pageSize":1.5}),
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
fn malformed_results_and_http_errors_are_not_documents() {
    for body in ["<html>", "{}", r#"{"results":[null]}"#, r#"{"results":{}}"#] {
        assert!(documents(Shape::Page, 200, body.as_bytes()).is_err());
    }
    let Err(NodeError::Execution(message)) = documents(Shape::Single, 403, b"private details")
    else {
        panic!()
    };
    assert!(message.contains("403"));
    assert!(!message.contains("private"));
}
