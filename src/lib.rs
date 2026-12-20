use guest::wormation::node::host::{self, HttpRequest, HttpResponse};
use serde_json::{Value, json};
use wormation_plugin_sdk::guest::{self, Context, Descriptor, NodeError, NodeResult, PortItems};

struct Paperless;

impl guest::exports::wormation::node::node::Guest for Paperless {
    fn descriptors() -> Vec<Descriptor> {
        vec![Descriptor {
            kind: "paperless-ngx.api".into(),
            display_name: "Paperless-ngx".into(),
            category: "Integrations".into(),
            description: "Get, list or search Paperless-ngx documents.".into(),
            icon: "plugin:paperless".into(),
            inputs: vec!["main".into()],
            outputs: vec!["main".into()],
            dynamic_outputs: false,
            config_schema: json!({"fields":[
                {"name":"resource","label":"Resource","type":"select","default":"document",
                 "options":[{"value":"document","label":"Document"}]},
                {"name":"operation","label":"Operation","type":"select","default":"getMany",
                 "options":[{"value":"get","label":"Get"},{"value":"getMany","label":"Get Many"},
                            {"value":"search","label":"Search"}]},
                {"name":"documentId","label":"Document ID","type":"number","showIf":{"operation":["get"]}},
                {"name":"query","label":"Search Query","type":"string","placeholder":"title:invoice",
                 "showIf":{"operation":["search"]}},
                {"name":"page","label":"Page","type":"number","default":1,"showIf":{"operation":["getMany","search"]}},
                {"name":"pageSize","label":"Page Size","type":"number","default":25,"showIf":{"operation":["getMany","search"]}},
                {"name":"fullPermissions","label":"Full Permissions","type":"boolean","default":false}
            ]}).to_string(),
        }]
    }

    fn output_ports(_: String, _: String) -> Vec<String> {
        vec!["main".into()]
    }

    fn execute(_: String, ctx: Context) -> Result<NodeResult, NodeError> {
        execute_with(&ctx, host::http_fetch)
    }
}

fn execute_with(
    ctx: &Context,
    fetch: impl FnOnce(&HttpRequest) -> Result<HttpResponse, String>,
) -> Result<NodeResult, NodeError> {
    let config = guest::parse_config(ctx)?;
    let (request, shape) = request(&config)?;
    let response = fetch(&request).map_err(|error| request_error(&error))?;
    let items = documents(shape, response.status, &response.body)?;
    Ok(NodeResult::Output(vec![PortItems {
        port: "main".into(),
        items: items.to_string(),
    }]))
}

fn request_error(error: &str) -> NodeError {
    // The host collapses DNS, TLS and connection failures into one error.
    // Never echo arbitrary transport errors, which may contain the search URL.
    let detail = match error {
        "plugin HTTP request failed" => {
            "Check DNS and TLS from the worker. For a private address, check the tenant allowlist under Admin settings → Network access."
        }
        "plugin HTTP target is not allowed" => {
            "Wormation denied the destination. Check the selected credential and its approved origin."
        }
        "plugin HTTP response exceeds 2 MiB" | "redacted plugin HTTP response exceeds 2 MiB" => {
            "Response exceeds Wormation's 2 MiB limit. For lists or searches, reduce Page Size."
        }
        "plugin HTTP deadline exceeded" => "Wormation timed out waiting for the server.",
        _ => "Check the connection and worker logs.",
    };
    NodeError::Execution(format!("Paperless-ngx request failed. {detail}"))
}

enum Shape {
    Single,
    Page,
}

fn positive(config: &Value, key: &str, default: Option<u32>) -> Result<u32, NodeError> {
    let number = match config.get(key) {
        None | Some(Value::Null) => default.map(f64::from),
        Some(value) => value.as_f64(),
    };
    number
        .filter(|n| n.fract() == 0.0 && (1.0..=u32::MAX as f64).contains(n))
        .map(|n| n as u32)
        .ok_or_else(|| NodeError::Config(format!("{key} must be a positive integer")))
}

fn request(config: &Value) -> Result<(HttpRequest, Shape), NodeError> {
    if !config.is_object() || config.get("resource").is_some_and(|v| v != "document") {
        return Err(NodeError::Config("Expected document resource".into()));
    }
    let operation = match config.get("operation") {
        None | Some(Value::Null) => "getMany",
        Some(v) => v.as_str().unwrap_or_default(),
    };
    let (mut suffix, shape) = match operation {
        "get" => (
            format!("{}/", positive(config, "documentId", None)?),
            Shape::Single,
        ),
        "getMany" | "search" => {
            let page = positive(config, "page", Some(1))?;
            let size = positive(config, "pageSize", Some(25))?;
            let mut params = format!("?page={page}&page_size={size}");
            if operation == "search" {
                let query = config["query"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| NodeError::Config("Search Query is required".into()))?;
                params.push_str("&query=");
                params.push_str(&urlencoding::encode(query));
            }
            (params, Shape::Page)
        }
        _ => return Err(NodeError::Config("Unknown document operation".into())),
    };
    match config.get("fullPermissions") {
        None | Some(Value::Null | Value::Bool(false)) => {}
        Some(Value::Bool(true)) => {
            suffix.push(if suffix.contains('?') { '&' } else { '?' });
            suffix.push_str("full_perms=true");
        }
        _ => {
            return Err(NodeError::Config(
                "Full Permissions must be a boolean".into(),
            ));
        }
    }
    // The host provides the normalized origin and applies auth only there.
    let origin = config["credential"]["origin"]
        .as_str()
        .and_then(|s| s.strip_prefix("https://"))
        .map(|s| s.trim_end_matches('/'))
        .filter(|s| {
            !s.is_empty()
                && !s.contains(['/', '\\', '?', '#', '@'])
                && !s.contains(char::is_whitespace)
        })
        .ok_or_else(|| NodeError::Config("Select a Paperless-ngx HTTPS credential".into()))?;
    Ok((
        HttpRequest {
            method: "GET".into(),
            url: format!("https://{origin}/api/documents/{suffix}"),
            headers: vec![("accept".into(), "application/json".into())],
            body: None,
        },
        shape,
    ))
}

fn documents(shape: Shape, status: u16, body: &[u8]) -> Result<Value, NodeError> {
    if status != 200 {
        let message = match status {
            401 => "authentication failed",
            403 => "access denied",
            404 => "document, page or endpoint not found",
            429 => "rate limit exceeded",
            _ => "request failed",
        };
        return Err(NodeError::Execution(format!(
            "Paperless-ngx {message} (HTTP {status})"
        )));
    }
    let invalid = || NodeError::Execution("Unexpected Paperless-ngx document response".into());
    let mut value: Value = serde_json::from_slice(body).map_err(|_| invalid())?;
    let items = match shape {
        Shape::Single => Value::Array(vec![value]),
        Shape::Page => value.get_mut("results").ok_or_else(invalid)?.take(),
    };
    if !items
        .as_array()
        .is_some_and(|docs| docs.iter().all(|d| d["id"].is_u64()))
    {
        return Err(invalid());
    }
    Ok(items)
}

guest::export!(Paperless with_types_in guest);

#[cfg(test)]
mod tests;
