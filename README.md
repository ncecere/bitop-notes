<img src="assets/icon.svg" width="64" height="64" alt="">

# bitop-notes

An agent-native, Obsidian-style Markdown vault built in Rust with first-class **MCP (Streamable HTTP)** support and configurable **PARA** organization.

## Architecture

- **`crates/bitop-core`** — Plain `.md` vault on disk, YAML frontmatter / `[[wikilink]]` / `#tag` / heading parser, rebuildable SQLite FTS5 + link graph index (`.bitop/index.db`), live filesystem watcher, atomic writes + SHA-256 optimistic locking, and PARA preset workflows (`capture_inbox`, `archive_note`, `para_overview`).
- **`crates/bitop-mcp`** — Official `rmcp` MCP server exposing 17 note/graph/PARA tools plus `note:///<path>` and `vault:///overview` resources.
- **`crates/bitop-server`** — Axum HTTP server hosting `/mcp` (Streamable HTTP), `/healthz`, `/readyz`, `/api/v1/overview`, and bearer-token auth. Designed to host the upcoming **Topcoat** web UI and serve the upcoming **GPUI** desktop app.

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
    ├── index.db   # Rebuildable SQLite FTS5 + link graph cache
    └── trash/     # Soft-deleted notes
```

## Run Locally

```bash
BITOP_VAULT_PATH=./vault \
BITOP_API_TOKEN=dev-secret \
cargo run -p bitop-server
```

Endpoints:
- MCP (Streamable HTTP): `http://127.0.0.1:8080/mcp` (header `Authorization: Bearer dev-secret`)
- Health / Readiness: `http://127.0.0.1:8080/healthz`, `http://127.0.0.1:8080/readyz`

## Build Container & Deploy to Kubernetes

```bash
docker build -t ghcr.io/ncecere/bitop-notes:latest .
docker push ghcr.io/ncecere/bitop-notes:latest

kubectl create secret generic bitop-notes-secret \
  --from-literal=api-token="$(openssl rand -hex 32)"
kubectl apply -k deploy/k8s
```

Update `image` and `BITOP_ALLOWED_HOSTS` (your Ingress domain, e.g. `notes.example.com`) in `deploy/k8s/deployment.yaml` before exposing via Ingress or Gateway API.
