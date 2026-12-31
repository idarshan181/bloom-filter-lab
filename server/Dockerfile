# Build context is the repo root (compose sets it), so viz/ can be copied in.
FROM rust:1-slim AS build
WORKDIR /src
# Dependencies first, in their own cached layer: only Cargo.toml/Cargo.lock changes rebuild them.
COPY server/Cargo.toml server/Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs && touch src/lib.rs \
  && cargo build --release && rm -rf src
COPY server/src ./src
# touch so cargo sees the real sources as newer than the dummy build
RUN touch src/main.rs src/lib.rs && cargo build --release

FROM debian:stable-slim
COPY --from=build /src/target/release/bloom-filter-lab /usr/local/bin/bloom-filter-lab
COPY viz /srv/viz
ENV VIZ_DIR=/srv/viz API_PORT=8002
EXPOSE 8002
CMD ["bloom-filter-lab"]
