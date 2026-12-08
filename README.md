<img src="assets/icon.svg" width="64" height="64" alt="">

# bitop-notes

An agent-native, Obsidian-style Markdown vault built in Rust with first-class **MCP (Streamable HTTP)** support, configurable **PARA** organization, a mobile-first **Topcoat** web UI, and a REST/WebSocket API for the upcoming **GPUI** desktop client.

## Architecture

- **`crates/bitop-core`** — Plain `.md` vault on disk, YAML frontmatter / `[[wikilink]]` / `#tag` / heading parser, rebuildable SQLite FTS5 + link graph + activity log (`.bitop/index.db`), live filesystem watcher, atomic writes + SHA-256 optimistic locking, and PARA preset workflows (`capture_inbox`, `archive_note`, `para_overview`).
- **`crates/bitop-mcp`** — Official `rmcp` MCP server exposing 18 note/graph/PARA/activity tools plus `note:///<path>` and `vault:///overview` resources.
- **`crates/bitop-web`** — Mobile-first **Topcoat** server-rendered Rust web app: PARA dashboard, quick capture to Inbox, rendered GFM Markdown with clickable `[[wikilinks]]`, full-text search, note editor with revision conflict checks, one-tap Archive/Trash, Agent Activity Log, and token cookie sign-in.
- **`crates/bitop-server`** — Axum HTTP server combining `/mcp` (Streamable HTTP), `/api/v1/*` REST API + `/api/v1/events` WebSocket stream, `/healthz`, `/readyz`, bearer-token auth, and the mounted Topcoat web router.

## PARA Vault Layout (Configurable)

On first run, `bitop-server` creates `.bitop/config.toml` and scaffolds:

```text
<vault>/
├── 00-inbox/      # Quick captures & agent findings awaiting triage
├── 10-projects/   # Active, goal-driven projects
├── 20-areas/      # Ongoing areas of responsibility
├── 30-resources/  # Reference topics & research
├── 40-archive/    # Completed/inactive notes (links auto-rewritten on archive)
├── daily/         # Daily notes (YYYY-MM-DD.md)
└── .bitop/
    ├── config.toml
    ├── index.db   # Rebuildable SQLite FTS5 + link graph + activity cache
    └── trash/     # Soft-deleted notes
```

## Run Locally

```bash
BITOP_VAULT_PATH=./vault \
BITOP_API_TOKEN=dev-secret \
cargo run -p bitop-server
```

Endpoints:
- **Topcoat Web UI:** `http://127.0.0.1:8080/` (sign in with `BITOP_API_TOKEN`, or open directly when unset)
- **MCP (Streamable HTTP):** `http://127.0.0.1:8080/mcp` (`Authorization: Bearer dev-secret`)
- **REST & WebSocket API:** `http://127.0.0.1:8080/api/v1/*` and `ws://127.0.0.1:8080/api/v1/events`
- **Health / Readiness:** `http://127.0.0.1:8080/healthz`, `http://127.0.0.1:8080/readyz`

## Build Container & Deploy to Kubernetes

```bash
docker build -t ghcr.io/ncecere/bitop-notes:latest .
docker push ghcr.io/ncecere/bitop-notes:latest

kubectl create secret generic bitop-notes-secret \
  --from-literal=api-token="$(openssl rand -hex 32)"
kubectl apply -k deploy/k8s
```

Update `image` and `BITOP_ALLOWED_HOSTS` (your Ingress domain, e.g. `notes.example.com`) in `deploy/k8s/deployment.yaml` before exposing via Ingress or Gateway API.
