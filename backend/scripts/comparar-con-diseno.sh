#!/usr/bin/env bash
# Compara las tablas que ya crean las migraciones reales con las del diseño (docs/diseno/esquema.sql):
# columnas, tipos, nulos y seguridad por filas. Falla si una tabla difiere o si una migración agrega
# algo que el diseño no tiene; solo avisa de lo que el diseño tiene y las migraciones aún no (fases
# siguientes). Usa la base de `make dev`.
set -euo pipefail
cd "$(dirname "$0")/../.."
psql() { docker compose exec -T db psql -v ON_ERROR_STOP=1 -U notiasis_propietario "$@"; }
for base in notiasis_cmp_diseno notiasis_cmp_migrado; do
  psql -d postgres -q -c "DROP DATABASE IF EXISTS $base WITH (FORCE)" -c "CREATE DATABASE $base"
done
trap 'for base in notiasis_cmp_diseno notiasis_cmp_migrado; do psql -d postgres -q -c "DROP DATABASE IF EXISTS $base WITH (FORCE)" >/dev/null; done' EXIT
psql -d notiasis_cmp_diseno -q < docs/diseno/esquema.sql >/dev/null
docker compose run --rm --no-deps -e DATABASE_URL=postgres://notiasis_propietario@db:5432/notiasis_cmp_migrado migraciones >/dev/null

COLUMNAS="SELECT c.table_schema || '.' || c.table_name || '|' || c.column_name || '|' ||
                 coalesce(c.domain_schema || '.' || c.domain_name, c.udt_schema || '.' || c.udt_name) || '|' ||
                 c.is_nullable || '|' || coalesce(c.column_default, '')
          FROM information_schema.columns c
          JOIN information_schema.tables t USING (table_schema, table_name)
          WHERE t.table_type = 'BASE TABLE' AND c.table_schema NOT IN ('pg_catalog', 'information_schema', 'public')"
RLS="SELECT n.nspname || '.' || c.relname || '|rls|' || c.relrowsecurity
     FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
     WHERE c.relkind = 'r' AND n.nspname NOT IN ('pg_catalog', 'information_schema', 'public')"
DIR=$(mktemp -d)
trap 'rm -rf "$DIR"; for base in notiasis_cmp_diseno notiasis_cmp_migrado; do psql -d postgres -q -c "DROP DATABASE IF EXISTS $base WITH (FORCE)" >/dev/null; done' EXIT
for base in diseno migrado; do
  { psql -d "notiasis_cmp_$base" -tA -c "$COLUMNAS"; psql -d "notiasis_cmp_$base" -tA -c "$RLS"; } > "$DIR/$base"
done

python3 -I - "$DIR/diseno" "$DIR/migrado" <<'PY'
import sys
def leer(ruta):
    filas = {}
    for linea in open(ruta, encoding="utf-8"):
        partes = linea.rstrip("\n").split("|")
        if len(partes) >= 3:
            filas[(partes[0], partes[1])] = "|".join(partes[2:])
    return filas
diseno, migrado = leer(sys.argv[1]), leer(sys.argv[2])
tablas = {tabla for tabla, _ in migrado}
errores, pendientes = [], []
for clave, valor in sorted(migrado.items()):
    if clave not in diseno:
        errores.append(f"{clave[0]}.{clave[1]}: está en las migraciones y no en el diseño ({valor})")
    elif diseno[clave] != valor:
        errores.append(f"{clave[0]}.{clave[1]}: diseño «{diseno[clave]}» ≠ migraciones «{valor}»")
for clave in sorted(diseno):
    if clave[0] in tablas and clave not in migrado:
        pendientes.append(f"{clave[0]}.{clave[1]}")
for p in pendientes:
    print(f"aviso · aún no migrado (fase siguiente): {p}")
for e in errores:
    print(f"ERROR · {e}")
if errores:
    sys.exit(1)
print(f"ok · {len(tablas)} tablas migradas coinciden con el diseño (columnas, tipos, nulos, valores por omisión y RLS)")
PY
