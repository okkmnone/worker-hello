set windows-shell := ["cmd.exe", "/c"]

_default:
    just --list

db-mig-create name='dummy':
    wrangler d1 migrations create worker-hello-db {{ name }}

db-mig-init:
    just db-mig-create init

deploy:
    wrangler d1 migrations apply worker-hello-db --remote
    wrangler deploy

dev: fmt
    wrangler d1 migrations apply worker-hello-db --local
    wrangler dev

dry-run: fmt
    wrangler deploy --dry-run

fmt:
    cargo fmt
