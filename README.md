# Paperless-ngx for Wormation

`paperless-ngx.api` is a read-only Rust node for the [Paperless-ngx REST API](https://docs.paperless-ngx.com/api/).
Each execution makes one GET request, regardless of the number of input items.

| Document operation | Settings | Output on `main` |
| --- | --- | --- |
| Get | Document ID, e.g. `42` | One document including extracted text |
| Get Many (default) | Page (1), Page Size (25) | One item per document on that page |
| Search | Search Query, e.g. `title:invoice`, Page (1), Page Size (25) | One item per hit including `__search_hit__` |

IDs, page numbers and page sizes must be positive integers. Get returns the
document directly. Get Many and Search emit the documents in `results` in API
order. Empty pages skip downstream actions. The node does not follow `next`.
For example, a page with `{"results":[{"id":42,"tags":[2,4]},{"id":3}]}`
produces two items. In the next node, `{{ $json.id }}` yields `42` then `3`.
The first item's `tags` stays an array. Extracted `content` and `__search_hit__`
remain on the document when present. A missing document ID fails the whole response.

Enable **Full Permissions** on any operation to request user and group permission
details (`full_perms=true`). This is off by default. It changes neither access
rights nor output formatting.

## Connect

Versions 1.0.0 and 1.0.1 require **Wormation v0.36.0 or later** on the server and all
workers for `auth.prefix`. For Core v0.28.0–v0.35.0 use plugin v0.2.0.
Install the `.wormation-plugin` as a tenant package, approve the credential types
you need and activate it. Choose **Integrations → Paperless-ngx** in the node
palette and select a saved connection.
Use an HTTPS origin such as `https://paperless.example.com`, without `/api`
or a subdirectory. For private addresses, check the tenant allowlist in
**Admin settings → Network access** and the worker's TLS trust.
The host applies credentials only at the selected origin. Use **Test connection**
to check `GET /api/documents/` with an account that can view documents.

- **API token (recommended):** Paste only the token from **My Profile** in
  Paperless-ngx. The worker adds `Token ` automatically to the Authorization header.
- **Basic:** Enter your Paperless username and password.

## Upgrade

Version **1.0.1** rebuilds the node with SDK 0.3.0 (`guest`, WIT 0.2.0).
The settings, requests, item counts and expressions from 1.0.0 still work.
Keep the old package, credentials and grants active for pinned flows and queued
runs. Approve and enable 1.0.1 separately. Select it in a draft and bind a
compatible connection. Verify the IDs and downstream counts for a populated
and an empty page before publishing. To roll back, restore the previous flow
revision without replaying downstream writes.

Upgrading from 0.x? Add the new node version to your draft. Create a new token
credential pointing directly at Paperless-ngx. Omit the `Token ` prefix used in 0.2.0.
Test the connection and save the draft before retiring the old version.

In the editor, switch between operations and verify that only relevant settings
appear. Save and reopen the node, list a page, get a returned ID, then search for
a known title. Check that removing the credential or using a different origin
prevents authenticated access.

## Build and test

Use Rust with `wasm32-unknown-unknown`, `wasm-tools`, Python 3 and a
`wormation-server` CLI v0.36.0 or later.
Set `WORMATION_SERVER` to the CLI path if it isn't on `PATH`.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-tools --locked
sh build.sh
python3 check.py
wormation-server plugin pack --manifest manifest.toml --component plugin.wasm \
  --output paperless-ngx-1.0.1.wormation-plugin
```

`cargo test --locked` tests request construction and response handling with fixtures.
`check.py` also tests validation and denied HTTP access in the offline host for
both `plugin.wasm` and a temporary tenant package.

For integration checks, use Docker and a sibling Wormation checkout with its
debug server, Admin UI dependencies and isolated worker built by
`crates/plugin-host/fixtures/mock_worker.py`. From this checkout run:

```sh
python3 -B parity.py --core ../../wormation \
  paperless-ngx-1.0.0.wormation-plugin paperless-ngx-1.0.1.wormation-plugin
```

The fixture uses disposable PostgreSQL and loopback HTTP. It checks token and
Basic connections, saved drafts with `{{ $json.id }}`, exact request counts,
failures and cross-origin redirects. With both bundles it also compares the
forms and restores the original revision. Omit the first path for a standalone
check of the new package. Pushing a matching `v` version tag runs the release workflow.
