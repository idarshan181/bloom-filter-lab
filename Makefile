.PHONY: up down test test-int dev scan hooks logs

up:
	docker compose up -d --build --wait

down:
	docker compose down -v

test:
	! docker compose config | grep -q 'published: "5432"'  # host port 5432 stays free, after .env and env vars
	cd server && cargo test --release

# Integration tests start their own Postgres 18 with testcontainers.
test-int:
	cd server && cargo test --release -- --ignored

logs:
	docker compose logs -f app

dev:
	cd server && cargo run --release

scan:
	gitleaks detect --no-banner --redact

hooks:
	git config core.hooksPath .githooks
