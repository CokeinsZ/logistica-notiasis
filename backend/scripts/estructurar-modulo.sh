#!/usr/bin/env bash
# Crea un módulo nuevo con la plantilla de `modulos/envios` (ver su README.md): capas, migración
# inicial y README. Compila y pasa clippy tal como queda. Sus pruebas con PostgreSQL van en
# `crates/app/tests/<módulo>.rs`, con la aplicación completa (el script imprime los pasos).
#
#   ./backend/scripts/estructurar-modulo.sh productos "Productos de cada empresa y su catálogo."
#
# Después hay que conectarlo en `crates/app` (el script imprime los pasos).
set -euo pipefail
cd "$(dirname "$0")/.."

nombre=${1:-}
descripcion=${2:-}
if [[ ! $nombre =~ ^[a-z][a-z0-9_]{1,30}$ ]] || [ -z "$descripcion" ]; then
  echo "Uso: $0 <nombre_en_minusculas> \"<Descripción en una línea.>\"" >&2
  exit 2
fi
if [[ $descripcion == *[\"\\]* ]]; then
  echo "La descripción no puede tener comillas dobles ni barras invertidas." >&2
  exit 2
fi
destino="modulos/$nombre"
if [ -e "$destino" ]; then
  echo "Ya existe $destino." >&2
  exit 1
fi

# Tipo en CamelCase: por_pasar → PorPasar.
tipo=""
IFS=_ read -ra partes <<< "$nombre"
for parte in "${partes[@]}"; do tipo+="${parte^}"; done

# La versión de la migración va después de todas las existentes (el migrador las aplica en orden).
ultima=$(find crates modulos -path '*/migraciones/*.sql' -printf '%f\n' | cut -d_ -f1 | sort -n | tail -1)
ahora=$(date -u +%Y%m%d%H%M%S)
version=$(( ahora > ${ultima:-0} ? ahora : ultima + 100 ))

mkdir -p "$destino"/{migraciones,src/{dominio,aplicacion,infraestructura,http}}

cat > "$destino/Cargo.toml" <<EOF
[package]
name = "$nombre"
description = "$descripcion"
version.workspace = true
edition.workspace = true
rust-version.workspace = true
publish.workspace = true

[dependencies]
# Con el primer caso de uso se suman, como en envios: async-trait, auditoria, contratos,
# notificaciones, nucleo, plataforma, serde, serde_json y thiserror (Cargo avisa si una sobra).
axum.workspace = true
sqlx.workspace = true
utoipa.workspace = true
utoipa-axum.workspace = true

[dev-dependencies]
# Las pruebas de casos de uso usan dobles en memoria (nucleo::SinTransaccion, AuditoriaEnMemoria…).
tokio.workspace = true

[lints]
workspace = true
EOF

cat > "$destino/migraciones/${version}_${nombre}__esquema.sql" <<EOF
-- Módulo \`$nombre\` · esquema.
-- Dueño: backend/modulos/$nombre. Solo este módulo escribe en el esquema \`$nombre\`.
--
-- Cada tabla con datos de una empresa lleva empresa_id, llaves compuestas (empresa_id, …) hacia
-- sus padres y termina con:
--   CALL nucleo.aislar_por_empresa('$nombre.tabla');
-- \`make verificar-rls\` falla si una tabla con empresa_id queda sin seguridad por filas.

CREATE SCHEMA $nombre;
EOF

cat > "$destino/src/lib.rs" <<EOF
//! Módulo \`$nombre\`: $descripcion
//!
//! Sigue la plantilla de los módulos (\`modulos/envios/README.md\`). Hacia afuera publica
//! únicamente [\`api\`] (lo que otros módulos pueden usar), [\`Modulo$tipo\`] (lo que usa la raíz
//! de composición) y [\`MIGRACIONES\`]. Todo lo demás es privado del crate.

pub mod api;
mod aplicacion;
mod dominio;
mod http;
mod infraestructura;
mod modulo;

pub use modulo::Modulo$tipo;

/// Migraciones del esquema \`$nombre\`.
pub static MIGRACIONES: sqlx::migrate::Migrator = sqlx::migrate!("./migraciones");
EOF

cat > "$destino/src/api.rs" <<EOF
//! Fachada del módulo para otros módulos: lo único que pueden usar de \`$nombre\`.
EOF

cat > "$destino/src/modulo.rs" <<EOF
//! Construcción del módulo: recibe sus dependencias y entrega rutas y documentación.

use axum::Router;
use sqlx::PgPool;

use crate::http;

/// Con el primer caso de uso, guarde aquí \`Arc<CasosDeUso<UnidadDeTrabajo>>\` y páselo como estado
/// del enrutador (\`http::enrutador().with_state(...)\`), como en \`envios\`.
#[derive(Debug, Clone)]
pub struct Modulo$tipo;

impl Modulo$tipo {
    pub fn nuevo(_pool: PgPool) -> Self {
        Self
    }

    /// Rutas del módulo, relativas a \`/api/v1\`.
    pub fn rutas(&self) -> Router {
        http::enrutador().into()
    }

    /// Especificación OpenAPI de las rutas del módulo (relativas a \`/api/v1\`).
    pub fn documentacion() -> utoipa::openapi::OpenApi {
        http::enrutador().into_openapi()
    }
}
EOF

cat > "$destino/src/dominio/mod.rs" <<'EOF'
//! Reglas puras del módulo: sin SQL, sin HTTP, sin otros módulos. Tipos que solo se construyen
//! válidos, con sus pruebas unitarias al lado.
EOF

cat > "$destino/src/aplicacion/mod.rs" <<'EOF'
//! Casos de uso del módulo. Dependen de puertos (traits), nunca de SQLx ni de Axum.
//!
//! Con el primero, agregue aquí, como en `envios`: `CasosDeUso<C>` (un struct genérico en el
//! contexto transaccional, con un archivo por área), `errores.rs` (con `ErrorDeAplicacion`) y
//! `pruebas.rs` (dobles en memoria con `C = ()`).

mod puertos;
EOF
cat > "$destino/src/aplicacion/puertos.rs" <<'EOF'
//! Puertos: lo que el módulo necesita del exterior, como traits genéricos en el contexto
//! transaccional `C`. Los implementan `infraestructura` (PostgreSQL) y los dobles de las pruebas.
EOF

cat > "$destino/src/infraestructura/mod.rs" <<'EOF'
//! Adaptadores: implementan los puertos de `aplicacion`. SQLx no sale de esta carpeta.
EOF

cat > "$destino/src/http/mod.rs" <<EOF
//! Rutas HTTP del módulo (relativas a \`/api/v1\`) y su documentación OpenAPI. Solo traduce entre
//! HTTP y los casos de uso: sin reglas de negocio.

use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;

/// Rutas del módulo con su documentación OpenAPI: las dos salen de la misma lista. Cada ruta se
/// agrega con \`.routes(routes!(manejador))\`; un \`routes!\` junta solo los métodos de una misma ruta.
pub(crate) fn enrutador() -> OpenApiRouter {
    OpenApiRouter::with_openapi(Documentacion::openapi())
}

#[derive(OpenApi)]
#[openapi(tags((name = "$nombre", description = "$descripcion")))]
struct Documentacion;
EOF

cat > "$destino/README.md" <<EOF
# Módulo \`$nombre\`

$descripcion

Sigue la plantilla de [\`envios\`](../envios/README.md): capas, reglas y cómo agregar un caso de uso.

| | |
|---|---|
| Esquema | \`$nombre\` |
| Casos de uso | — |
| Rutas | — |
| Pantalla | — |
EOF

cat <<EOF
Listo: $destino (migración ${version}_${nombre}__esquema.sql).

Para conectarlo:
  1. backend/Cargo.toml, en [workspace.dependencies]:   $nombre = { path = "modulos/$nombre" }
  2. crates/app/Cargo.toml, en [dependencies]:           $nombre.workspace = true
  3. crates/app/src/migraciones.rs, en origenes():       OrigenMigraciones { modulo: "$nombre", migraciones: &$nombre::MIGRACIONES }
  4. crates/app/src/composicion.rs: campo $nombre: Modulo$tipo con Modulo$tipo::nuevo(pool.clone())
  5. crates/app/src/enrutador.rs: .merge(composicion.$nombre.rutas()) dentro de v1
  6. crates/app/src/openapi.rs, en de_los_modulos():     ("$nombre", Modulo$tipo::documentacion())
  7. Cada ruta nueva se clasifica en crates/app/tests/matriz_de_acceso.rs (si no, su prueba falla).
  8. Las pruebas con PostgreSQL, en crates/app/tests/$nombre.rs (ver envios.rs).
  9. make openapi && make backend-lint && make backend-pruebas
EOF
