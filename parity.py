"""Check one or more local bundles in order against a disposable Wormation tenant."""
import argparse
import base64
import hashlib
import json
from pathlib import Path
import sys


ORIGIN = "https://paperless.example.com"
DOCUMENTS = "/api/documents/"
INPUTS = [{"id": 11}, {"id": 12}, {"id": 13}]
PAGE = json.loads(Path("fixtures/page.json").read_text())
SEARCH = json.loads(Path("fixtures/search.json").read_text())
TOKEN = "fixture-paperless-token"
PASSWORD = "fixture-paperless-password"
BASIC = base64.b64encode(f"reader:{PASSWORD}".encode()).decode()


def install(api, call, path):
    bundle = json.loads(path.read_bytes())
    digest = hashlib.sha256(base64.b64decode(bundle["component"])).hexdigest()
    plugin = api.install(call, path)
    kind, = plugin["kinds"]
    assert kind == f"tenantpkg.paperless-ngx.paperless-ngx.api@{plugin['version']}:{digest}"
    types = {r["strategy"]: r["id"] for r in plugin["credentialRequests"]}
    call("PluginService/SetPluginActivation", package="paperless-ngx", version=plugin["version"],
         installation=plugin["installation"], enabled=True, acknowledgeUnsigned=True,
         approvedTypes=list(types.values()))
    descriptor, = (t for t in call("FlowService/ListNodeTypes")["types"] if t["type"] == kind)
    schema = json.loads(descriptor["configSchemaJson"])
    # The host adds version-specific credential IDs to the guest's form.
    binding = schema.pop("pluginCredential")
    assert binding["version"] == plugin["version"] and binding["package"] == "paperless-ngx"
    assert binding["required"] and binding["type"] in binding["types"]
    assert set(binding["types"]) == set(types.values()) and len(types) == 2
    print(kind)
    return kind, types, schema


def draft(call, flow, kind, config, expected):
    start, = (n for n in flow["nodes"] if n["type"] == "trigger.start")
    output = dict(keepOnlySet=True, assignments=[dict(name="document", value="{{ $json.id }}")])
    flow.update(nodes=[start, dict(id="read", type=kind, configJson=json.dumps(config)),
                       dict(id="out", type="core.set", configJson=json.dumps(output))],
                edges=[{"from": start["id"], "to": "read"}, {"from": "read", "to": "out"}])
    call("FlowService/SaveFlow", flow=flow, expectedDraftVersion=flow["draftVersion"])
    saved = call("FlowService/GetFlow", id=flow["id"])["flow"]
    node = next(n for n in saved["nodes"] if n["id"] == "read")
    assert node["type"] == kind and json.loads(node["configJson"]) == config
    run = call("RunService/StartRun", flowId=saved["id"], draft=saved,
               inputJson=json.dumps(INPUTS))["runId"]
    call("RunService/WatchRun", runId=run)
    assert call("RunService/GetRun", runId=run)["state"]["run"]["status"] == "succeeded"
    for node_id, rows in [("read", expected), ("out", [{"document": d["id"]} for d in expected])]:
        data = call("RunService/GetNodeData", runId=run, nodeId=node_id, side="DATA_SIDE_OUTPUT")
        assert json.loads(data.get("itemsJson") or "[]") == rows, data.get("error")
    return saved


def check(api, paths):
    calls = []

    def respond(method, path, headers, body):
        calls.append(path)
        assert method == "GET" and not body
        assert headers["x-fixture-origin"] == ORIGIN
        assert headers.get_all("Authorization") == [authorization]
        return reply

    with api.tenant(respond) as call:
        flow = call("FlowService/CreateFlow", name="Paperless documents")["flow"]
        original = None
        for path in paths:
            kind, types, schema = install(api, call, path)
            if original:
                assert schema == original["schema"]
                assert call("FlowService/GetFlow", id=flow["id"])["flow"]["nodes"] == flow["nodes"]
            for strategy, fields, authorization in [
                ("Header: Authorization", dict(token=TOKEN), "Token " + TOKEN),
                ("Basic", dict(username="reader", password=PASSWORD), "Basic " + BASIC),
            ]:
                account = call("CredentialService/CreateCredential", name=f"{strategy} {path.stem}",
                               type=types[strategy], fields=dict(fields, origin=ORIGIN))["credential"]
                credential = account["id"]
                reply = 200, PAGE
                calls.clear()
                job = call("CredentialService/TestCredential", id=credential)
                events = call("CredentialService/WatchCredentialJob", jobId=job["jobId"])
                assert events[-1]["job"]["status"] == "succeeded" and calls == [DOCUMENTS]
                for config, suffix, reply, rows in [
                    ({}, "?page=1&page_size=25", (200, PAGE), PAGE["results"]),
                    (dict(operation="get", documentId=42), "42/", (200, SEARCH["results"][0]),
                     SEARCH["results"][:1]),
                    (dict(operation="search", query="title:invoice", fullPermissions=True),
                     "?page=1&page_size=25&query=title%3Ainvoice&full_perms=true",
                     (200, SEARCH), SEARCH["results"]),
                    (dict(operation="getMany", page=2), "?page=2&page_size=25", (200, {"results": []}), []),
                ]:
                    calls.clear()
                    flow = draft(call, flow, kind, dict(config, credential=credential), rows)
                    assert calls == [DOCUMENTS + suffix], calls
                for reply in [(401, {"detail": TOKEN}), (429, {"detail": PASSWORD}),
                              (307, {}, {"Location": "https://other.example.com/api/documents/"})]:
                    calls.clear()
                    result = api.run(call, kind, dict(credential=credential), INPUTS)
                    assert result["status"] == "failed" and f"HTTP {reply[0]}" in result["error"]
                    assert calls == [DOCUMENTS + "?page=1&page_size=25"]
                    for secret in (TOKEN, PASSWORD, BASIC):
                        assert secret not in json.dumps([account, events, result])
                print(strategy, "connection, four drafts, 401, 429 and cross-origin redirect passed")
            if not original and len(paths) > 1:
                flow = call("VersionService/PublishFlow", flowId=flow["id"],
                            expectedDraftVersion=flow["draftVersion"],
                            expectedPublishedVersion=flow.get("publishedVersion", "0"))["flow"]
                original = dict(schema=schema, version=flow["publishedVersion"], nodes=flow["nodes"])
        if original:
            calls.clear()
            restored = call("VersionService/RestoreVersion", flowId=flow["id"], version=original["version"],
                            expectedDraftVersion=flow["draftVersion"])["flow"]
            assert restored["nodes"] == original["nodes"] and not calls
            print("Schema, pin preservation and draft rollback passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--core", type=Path, default=Path("../../wormation"))
    parser.add_argument("bundles", type=Path, nargs="+")
    args = parser.parse_args()
    sys.path.insert(0, str(args.core.resolve() / "crates/plugin-host/fixtures"))
    import integration
    check(integration, args.bundles)
