# Stage 1: Build React + Vite Admin Web UI
FROM node:22-alpine AS frontend
WORKDIR /app/web
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
RUN npm run build

# Stage 2: Build static Rust gateway binary
FROM rust:alpine AS builder
RUN apk add --no-cache musl-dev gcc
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY migrations ./migrations
COPY src ./src
COPY --from=frontend /app/web/dist ./web/dist
RUN cargo build --release

# Stage 3: Runtime image with official Local Telegram Bot API binary
FROM aiogram/telegram-bot-api:latest
COPY --from=builder /app/target/release/mangobox /usr/local/bin/mangobox
RUN mkdir -p /data /tmp/telegram-bot-api \
    && chown -R 101:101 /data /tmp/telegram-bot-api

USER 101:101
EXPOSE 8080

ENTRYPOINT ["/usr/local/bin/mangobox"]
HEALTHCHECK --interval=30s --timeout=5s --start-period=15s --retries=3 \
    CMD ["/usr/local/bin/mangobox", "healthcheck"]
