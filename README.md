# Paperless-ngx for Wormation

`paperless-ngx.api` is a read-only Rust node for the [Paperless-ngx REST API](https://docs.paperless-ngx.com/api/).
Each execution makes one GET request, regardless of the number of input items.

| Document operation | Settings | Output on `main` |
| --- | --- | --- |
| Get | Document ID, e.g. `42` | One document including extracted text |
| Get Many (default) | Page (1), Page Size (25) | One item per document on that page |
| Search | Search Query, e.g. `title:invoice`, Page (1), Page Size (25) | One item per hit including `__search_hit__` |

IDs, page numbers and page sizes must be positive integers. Results retain API order
and document fields. Empty pages return no items. The node does not follow `next`.
Enable **Full Permissions** on any operation to request user and group permission
details (`full_perms=true`). This is off by default and does not grant extra access.

## Connect

On Wormation v0.28.0 or later, install the `.wormation-plugin` as a tenant package, approve the credential types
you need and activate it. Choose **Integrations → Paperless-ngx** in the node
palette and select a saved connection.
Use a public HTTPS origin such as `https://paperless.example.com`, without `/api`
or a subdirectory. Wormation blocks private network destinations for tenant packages.
The host applies credentials only at the selected origin. Use **Test connection**
to check `GET /api/documents/` with an account that can view documents.

- **API token:** Enter `Token <your-api-token>` including `Token` and one space.
  Get the token from **My Profile** in Paperless-ngx. The worker sends this secret
  verbatim as the `Authorization` header. Omit the header name.
- **Basic:** Enter your Paperless username and password.

Upgrading from 0.1.x? Add the new node version to your draft. Replace any proxy
credential with a new API token credential pointing directly at Paperless-ngx.
Test the connection and save the draft before retiring the old version.

In the editor, switch between operations and verify that only relevant settings
appear. Save and reopen the node, list a page, get a returned ID, then search for
a known title. Check that removing the credential or using a different origin
prevents authenticated access.

## Build and test

Use Rust with `wasm32-unknown-unknown`, `wasm-tools`, Python 3 and a
`wormation-server` CLI supporting Authorization headers (v0.28.0+).
Set `WORMATION_SERVER` to the CLI path if it isn't on `PATH`.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-tools --locked
sh build.sh
python3 check.py
wormation-server plugin pack --manifest manifest.toml --component plugin.wasm \
  --output paperless-ngx-0.2.0.wormation-plugin
```

`cargo test --locked` tests request construction and response handling with fixtures.
`check.py` also tests validation and denied HTTP access in the offline host for
both `plugin.wasm` and a temporary tenant package. Live authentication requires a tenant.
Pushing a matching `v` version tag runs the release workflow.
