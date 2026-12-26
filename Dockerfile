FROM rust:1-alpine AS build
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src src
COPY theme theme
RUN cargo build --release --locked

FROM alpine:3
COPY --from=build /src/target/release/yachiru /usr/local/bin/yachiru
WORKDIR /site
ENTRYPOINT ["yachiru"]
