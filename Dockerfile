FROM rust:1.88-slim AS builder
WORKDIR /app
COPY Cargo.toml Cargo.lock* ./
RUN mkdir -p src && echo "fn main() {}" > src/main.rs && echo "" > src/lib.rs \
    && (cargo build --release --locked 2>/dev/null || cargo build --release || true) && rm -rf src
COPY src ./src
RUN touch src/lib.rs && (test -f src/main.rs && touch src/main.rs || true) \
    && (cargo build --release --locked || cargo build --release)

FROM debian:bookworm-slim AS runtime
RUN groupadd --gid 10001 app && useradd --uid 10001 --gid 10001 --no-create-home --shell /usr/sbin/nologin app
COPY --from=builder /app/target/release/rusty-csv /usr/local/bin/app
USER 10001:10001
ENTRYPOINT ["/usr/local/bin/app"]
