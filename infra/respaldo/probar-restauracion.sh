#!/usr/bin/env bash
# OPS-02 · Prueba que un volcado se restaura. El servicio `respaldo` la corre cada semana con el del día; a mano:
# `probar-restauracion [volcado]` (sin nombre, el más reciente).
#
# Levanta un PostgreSQL 18 temporal y vacío dentro de este mismo contenedor (no toca la base de verdad ni necesita
# su rol dueño), restaura el volcado sin admitir ningún error y compara con su manifiesto las filas de cada tabla, la
# última migración y la seguridad por filas. Deja el resultado en estado.json y borra el temporal.
set -euo pipefail
# shellcheck source=comun.sh
. "${NOTIASIS_RESPALDO_LIB:-/usr/local/lib/notiasis-respaldo}/comun.sh"
con_candado

inicio=$(date +%s)
volcado=$(ubicar_volcado "${1:-}")
nombre=$(basename "${volcado:-${1:-ninguno}}")
manifiesto=${volcado%.dump}.json
# /var/lib/postgresql es un volumen de la imagen base: el temporal no crece dentro del contenedor.
temporal=${NOTIASIS_PRUEBA_DIR:-/var/lib/postgresql/prueba-restauracion}
errores=$(mktemp)

terminar() {
  pg_ctl -D "$temporal/datos" -m immediate stop >/dev/null 2>&1 || true
  rm -rf "$temporal" "$errores"
}
trap terminar EXIT

fallar() {
  local error
  error=$(resumir_error < "$errores")
  error=${error:-$1}
  log error "la prueba de restauración falló" archivo "$nombre" error "$error"
  registrar_estado prueba "$(jq -cn --arg fin "$(ahora_iso)" --arg archivo "$nombre" --arg error "$error" \
    '{ok: false, fin: $fin, archivo: $archivo, error: $error}')"
  exit 1
}

[ -n "$volcado" ] && [ -f "$volcado" ] || fallar "no hay volcado que probar"
[ -f "$manifiesto" ] || fallar "el volcado no tiene su manifiesto (${nombre%.dump}.json)"

# Un servidor de usar y tirar: sin red (solo su socket), sin fsync y con el mismo jit=off de la base.
rm -rf "$temporal"
mkdir -p "$temporal"
initdb -D "$temporal/datos" -U notiasis_propietario --auth=trust >/dev/null 2>>"$errores" || fallar "initdb falló"
pg_ctl -D "$temporal/datos" -l "$temporal/servidor.log" -w -t 120 \
  -o "-k $temporal -c listen_addresses='' -c fsync=off -c full_page_writes=off -c jit=off" start >/dev/null 2>>"$errores" \
  || { cat "$temporal/servidor.log" >> "$errores" 2>/dev/null; fallar "el servidor temporal no arrancó"; }
export PGHOST=$temporal PGUSER=notiasis_propietario PGDATABASE=notiasis
unset PGPASSWORD

# Los roles a los que el volcado da permisos (son de todo el servidor, no van en el volcado).
psql -X -q -d postgres -v ON_ERROR_STOP=1 2>>"$errores" <<'SQL' || fallar "no se pudo preparar la base temporal"
CREATE ROLE notiasis_app NOLOGIN;
CREATE ROLE notiasis_respaldo NOLOGIN;
CREATE DATABASE notiasis;
SQL
pg_restore --exit-on-error --single-transaction --no-password --dbname=notiasis "$volcado" 2>>"$errores" \
  || fallar "pg_restore falló"

diferencias=$(comparar_con_manifiesto "$manifiesto" 2>>"$errores") || {
  printf '%s\n' "$diferencias" >> "$errores"
  fallar "lo restaurado no coincide con el manifiesto"
}
sin_rls=$(tablas_sin_rls 2>>"$errores") || fallar "no se pudo revisar la seguridad por filas"
if [ -n "$sin_rls" ]; then
  printf 'tablas con empresa_id sin seguridad por filas: %s\n' "$(tr '\n' ' ' <<<"$sin_rls")" >> "$errores"
  fallar "falta seguridad por filas"
fi

segundos=$(( $(date +%s) - inicio ))
resumen=$(jq -c '{migracion, tablas: (.tablas | length), filas: ([.tablas[]] | add)}' "$manifiesto")
registrar_estado prueba "$(jq -cn --arg fin "$(ahora_iso)" --arg archivo "$nombre" --argjson segundos "$segundos" \
  --argjson resumen "$resumen" '{ok: true, fin: $fin, archivo: $archivo, segundos: $segundos, error: null} + $resumen')"
log info "restauración probada" archivo "$nombre" segundos "$segundos" \
  tablas "$(jq -r .tablas <<<"$resumen")" filas "$(jq -r .filas <<<"$resumen")"
