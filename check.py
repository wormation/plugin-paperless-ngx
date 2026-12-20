"""Exercise the REST logic, then check the component and package offline."""
import json
import os
from pathlib import Path
import subprocess
import tempfile

subprocess.run(["cargo", "test", "--locked"], check=True)
cli = [os.getenv("WORMATION_SERVER", "wormation-server"), "plugin"]
with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    bundle = root / "test.wormation-plugin"
    subprocess.run([*cli, "pack", "--manifest", "manifest.toml",
                    "--component", "plugin.wasm", "--output", bundle], check=True)
    manifest = json.loads(bundle.read_text())["manifest"]
    assert manifest["icons"]["paperless"].startswith("<svg")
    credentials = {entry["id"]: entry for entry in manifest["credential_types"]}
    assert credentials["token"]["auth"] == {
        "kind": "header", "name": "Authorization", "prefix": "Token ", "value": "token"
    }
    assert credentials["token"]["fields"][0]["secret"]
    assert credentials["basic"]["auth"]["kind"] == "basic"
    items = root / "items.json"
    items.write_text('[{"id":1},{"id":2}]')
    config = root / "config.json"
    for artifact in ("plugin.wasm", bundle):
        for settings, expected in [
            ({}, "Select a Paperless-ngx HTTPS credential"),
            ({"operation": "get", "documentId": -1}, "documentId must be a positive integer"),
            ({"operation": "get"}, "documentId must be a positive integer"),
            ({"operation": "search", "query": " "}, "Search Query is required"),
            ({"operation": "getMany", "page": 0}, "page must be a positive integer"),
            ({"operation": "getMany", "pageSize": 0}, "pageSize must be a positive integer"),
            ({"fullPermissions": "false"}, "Full Permissions must be a boolean"),
            ({"credential": {"origin": "https://paperless.example.com"}}, "Wormation denied the destination"),
        ]:
            config.write_text(json.dumps(settings))
            result = subprocess.run([*cli, "test", artifact, "--items", items, "--config", config],
                                    text=True, capture_output=True)
            assert result.returncode and expected in result.stderr, (artifact, settings, result)
print("Component and tenant package checks passed.")
