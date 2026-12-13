# Imagen única: el binario `notiasis` (papeles api, worker y migrar) y el frontend compilado, que sirve la
# misma API en /app/web (ADR 0013). Las migraciones van dentro del binario (sqlx::migrate!).
#
# Las dependencias se compilan en una capa aparte: un cambio de código no recompila axum, sqlx
# ni tokio. Funciona con el constructor clásico de Docker (no exige BuildKit).

# 0) Frontend: Astro genera archivos estáticos. En producción no hay Node.
FROM node:26-trixie-slim AS web
WORKDIR /web
RUN npm install --global pnpm@12.24.0
COPY frontend/package.json frontend/pnpm-lock.yaml ./
RUN pnpm install --frozen-lockfile
COPY frontend/ ./
RUN pnpm build

# 1) Receta: solo los manifiestos de Cargo, con su estructura de carpetas.
FROM rust:1.100.0-slim-trixie AS receta
WORKDIR /fuente
COPY backend/ ./
RUN mkdir /receta \
 && find . -path ./target -prune -o \( -name Cargo.toml -o -name Cargo.lock -o -name rust-toolchain.toml \) -print \
    | xargs -I{} cp --parents {} /receta

# 2) Compilación: primero un esqueleto con archivos vacíos (capa de dependencias), luego el código.
FROM rust:1.100.0-slim-trixie AS compilacion
WORKDIR /fuente
COPY --from=receta /receta ./
RUN for manifiesto in $(find crates modulos -name Cargo.toml); do \
      carpeta=$(dirname "$manifiesto"); mkdir -p "$carpeta/src"; \
      touch "$carpeta/src/lib.rs"; \
      if [ "$carpeta" = "crates/app" ]; then echo 'fn main() {}' > "$carpeta/src/main.rs"; fi; \
    done \
 && cargo build --release --locked --bin notiasis
COPY backend/ ./
# Las fuentes copiadas conservan su fecha: se actualiza para que Cargo recompile los crates propios.
RUN find crates modulos -name '*.rs' -exec touch {} + \
 && cargo build --release --locked --bin notiasis \
 && cp target/release/notiasis /notiasis

# 3) Imagen final mínima, sin compilador, con un usuario sin privilegios.
FROM debian:trixie-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10001 --home-dir /app --shell /usr/sbin/nologin notiasis
COPY --from=compilacion /notiasis /app/notiasis
COPY --from=web /web/dist /app/web
# Los comprobantes de anticipo (volumen `archivos`) y el estado de los respaldos (volumen `estado_respaldos`, solo
# lectura): un volumen nuevo toma el dueño de su carpeta, la misma en respaldo.Dockerfile.
RUN mkdir -p /datos/archivos /datos/estado-respaldos \
 && chown notiasis /datos/archivos /datos/estado-respaldos \
 && chmod 700 /datos/archivos /datos/estado-respaldos
USER notiasis
WORKDIR /app
ENV NOTIASIS_HTTP_DIRECCION=0.0.0.0:8080
EXPOSE 8080
ENTRYPOINT ["/app/notiasis"]
CMD ["api"]
