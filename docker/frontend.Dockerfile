# The app, served by nginx, which also passes /api on to the game server. The app
# expects to live under /rage/ on its host.

FROM rust:1-bookworm AS wasm
RUN curl -fsSL https://rustwasm.github.io/wasm-pack/installer/init.sh | sh
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
# The engine for the browser carries the bots' names and ratings.
COPY bots.json ./
COPY rage-core/ rage-core/
COPY rage-wasm/ rage-wasm/
# The workspace needs all its members, but not what is in this one.
COPY rage-server/Cargo.toml rage-server/
RUN mkdir -p rage-server/src/bin \
    && echo 'fn main() {}' | tee rage-server/src/main.rs > rage-server/src/bin/game-admin.rs
RUN cd rage-wasm && wasm-pack build --release --target web --out-dir ../frontend/pkg

FROM node:24-alpine AS app
RUN npm install -g pnpm@12.28.0
WORKDIR /app
COPY frontend/package.json frontend/pnpm-lock.yaml frontend/pnpm-workspace.yaml ./
COPY frontend/vendor/ vendor/
RUN pnpm install --frozen-lockfile
COPY frontend/ ./
COPY --from=wasm /app/frontend/pkg/ pkg/
RUN pnpm build

FROM nginx:1.30-alpine
COPY docker/nginx.conf /etc/nginx/conf.d/default.conf
RUN rm -rf /usr/share/nginx/html/*
COPY --from=app /app/dist/ /usr/share/nginx/html/
EXPOSE 80

HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
    CMD wget --quiet --spider http://127.0.0.1/ || exit 1
