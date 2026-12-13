#!/usr/bin/env bash
# Aplica las migraciones reales (`notiasis migrar`) en una base temporal y comprueba que toda tabla con
# empresa_id tenga la seguridad por filas activa (regla 11 del plan). Usa la base de `make dev`.
set -euo pipefail
cd "$(dirname "$0")/../.."
psql() { docker compose exec -T db psql -v ON_ERROR_STOP=1 -U notiasis_propietario "$@"; }
psql -d postgres -q -c 'DROP DATABASE IF EXISTS notiasis_verificacion WITH (FORCE)' -c 'CREATE DATABASE notiasis_verificacion'
trap "psql -d postgres -q -c 'DROP DATABASE IF EXISTS notiasis_verificacion WITH (FORCE)' >/dev/null" EXIT
docker compose run --rm --no-deps -e DATABASE_URL=postgres://notiasis_propietario@db:5432/notiasis_verificacion migraciones >/dev/null
sin_rls=$(psql -d notiasis_verificacion -tA <<'SQL'
SELECT c.oid::regclass
FROM pg_class c
JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE c.relkind IN ('r', 'p') AND NOT c.relrowsecurity
  AND n.nspname NOT IN ('pg_catalog', 'information_schema')
  AND EXISTS (SELECT 1 FROM pg_attribute a WHERE a.attrelid = c.oid AND a.attname = 'empresa_id' AND NOT a.attisdropped);
SQL
)
if [ -n "$sin_rls" ]; then
  echo "Tablas con empresa_id SIN seguridad por filas (agregue CALL nucleo.aislar_por_empresa en su migración):"
  echo "$sin_rls"
  exit 1
fi
tablas=$(psql -d notiasis_verificacion -tA -c "SELECT count(*) FROM pg_tables WHERE schemaname NOT IN ('pg_catalog', 'information_schema', 'public')")
echo "ok · ${tablas} tablas migradas; toda tabla con empresa_id tiene seguridad por filas"
