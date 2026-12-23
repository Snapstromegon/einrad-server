# Static musl build via `make release`, the same recipe as CI.
FROM docker.io/library/rust:alpine AS build
RUN apk add --no-cache musl-dev make nodejs-current npm git \
 && cargo install sqlx-cli --no-default-features --features sqlite,rustls
WORKDIR /src
COPY . .
ENV DATABASE_URL=sqlite:///tmp/build.sqlite?mode=rwc CARGO_BUILD_JOBS=2
RUN make release

FROM docker.io/library/alpine
# ffmpeg normalizes uploaded songs; tzdata for local times (backups, timeplan).
RUN apk add --no-cache ffmpeg tzdata
COPY --from=build /src/target/release/einrad-server /usr/local/bin/
# Working dir holds db, uploads, competition.toml and the .env the first-run setup writes.
WORKDIR /data
VOLUME /data
ENV TZ=Europe/Berlin HTTP_ADDRESS=0.0.0.0:3000 DATABASE_URL=sqlite://db.sqlite?mode=rwc
EXPOSE 3000
CMD ["einrad-server"]
