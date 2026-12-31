# The GitGit server with its web console. See deploy/server/README.md.
FROM node:22-bookworm-slim AS console
WORKDIR /src
RUN npm install -g pnpm@9.15.9
COPY apps/gm-console/package.json apps/gm-console/pnpm-lock.yaml ./
RUN pnpm install --frozen-lockfile
COPY apps/gm-console/ ./
RUN VITE_ENABLE_MOCKS=false pnpm build

FROM rust:1.98.1-bookworm AS server
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked --bin gitgit

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl git tini \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --user-group --home-dir /data gitgit \
    && mkdir -p /data/repos /data/vault \
    && chown -R gitgit:gitgit /data
COPY --from=server /src/target/release/gitgit /usr/local/bin/gitgit
COPY --from=console /src/dist /usr/share/gitgit/console
COPY LICENSE deploy/server/CORRESPONDING-SOURCE.md /usr/share/doc/gitgit/
ENV HOME=/data \
    GITGIT_BIND=0.0.0.0:8080 \
    GITGIT_REPOS_DIR=/data/repos \
    GITGIT_VAULT_FILE_ROOT=/data/vault \
    GITGIT_CONSOLE_DIR=/usr/share/gitgit/console
USER gitgit
WORKDIR /data
VOLUME /data
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s \
    CMD curl -fsS http://127.0.0.1:8080/api/health || exit 1
# git leaves processes behind, which only an init collects.
ENTRYPOINT ["tini", "--", "gitgit"]
CMD ["serve"]
