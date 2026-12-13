#!/usr/bin/env bash
# OPS-02 · Devuelve la base a un respaldo, sin borrar nada: restaura el volcado en una base nueva, la compara con su
# manifiesto y solo entonces cambia los nombres. La de ahora queda como `<base>_antes_<fecha>` para revisarla o
# borrarla después.
#
#   restaurar <volcado> [--base notiasis] [--si]
#
#   <volcado>  nombre (notiasis-2026-12-06T1500 o notiasis-2026-12-06, de hora/ o dia/) o ruta del archivo
#   --base     la base que se reemplaza (por omisión, PGDATABASE: notiasis)
#   --si       sin preguntar (para pruebas)
#
# Necesita el rol dueño: `docker exec -it -e PGUSER=notiasis_propietario -e PGPASSWORD=… <contenedor-respaldo> restaurar …`.
# Antes, detenga la API y el worker; después, vuelva a desplegar (aplica las migraciones que le falten al volcado).
# Paso a paso en docs/respaldos.md.
set -euo pipefail
# shellcheck source=comun.sh
. "${NOTIASIS_RESPALDO_LIB:-/usr/local/lib/notiasis-respaldo}/comun.sh"

uso() { echo "Uso: restaurar <volcado> [--base <base>] [--si]" >&2; exit 64; }
volcado="" base=${PGDATABASE:-notiasis} preguntar=1
while [ $# -gt 0 ]; do
  case $1 in
    --base) [ $# -ge 2 ] || uso; base=$2; shift 2 ;;
    --si) preguntar=0; shift ;;
    -*) uso ;;
    *) [ -z "$volcado" ] || uso; volcado=$1; shift ;;
  esac
done
[ -n "$volcado" ] || uso
[[ "$base" =~ ^[a-z_][a-z0-9_]*$ ]] || { echo "Nombre de base inválido: $base" >&2; exit 64; }
con_candado

archivo=$(ubicar_volcado "$volcado")
[ -n "$archivo" ] || { echo "No está el volcado «$volcado» en $HORA_DIR ni en $DIA_DIR" >&2; exit 1; }
manifiesto=${archivo%.dump}.json
pg_restore --list "$archivo" >/dev/null || { echo "$archivo no es un volcado válido" >&2; exit 1; }

nueva="${base}_restaurada"
antes="${base}_antes_$(date +%Y%m%d%H%M%S)"
admin() { PGOPTIONS="-c client_min_messages=warning" psql -X -q -At -v ON_ERROR_STOP=1 -d postgres "$@"; }

[ "$(admin -c 'SELECT rolsuper OR rolcreatedb FROM pg_roles WHERE rolname = current_user')" = t ] || {
  echo "Hace falta el rol dueño: -e PGUSER=notiasis_propietario -e PGPASSWORD=… (docs/respaldos.md)" >&2
  exit 1
}
# El nombre ya se validó (letras, números y _): puede ir en el SQL.
existe=$(admin -c "SELECT count(*) FROM pg_database WHERE datname = '$base'")
if [ "$existe" = 1 ]; then
  conectados=$(admin -c \
    "SELECT string_agg(DISTINCT usename || coalesce(' (' || nullif(application_name, '') || ')', ''), ', ')
     FROM pg_stat_activity WHERE datname = '$base' AND pid <> pg_backend_pid()")
  if [ -n "$conectados" ]; then
    echo "Hay conexiones abiertas a «$base»: $conectados." >&2
    echo "Detenga la API y el worker (docker stop …) y vuelva a intentar." >&2
    exit 1
  fi
fi

echo "Se restaurará $(basename "$archivo") ($(du -h "$archivo" | cut -f1)) en «$base»."
[ "$existe" = 1 ] && echo "La base de ahora no se borra: queda como «$antes»."
if [ "$preguntar" = 1 ]; then
  read -r -p "Escriba el nombre de la base para seguir: " respuesta
  [ "$respuesta" = "$base" ] || { echo "Cancelado."; exit 1; }
fi

inicio=$(date +%s)
log info "restaurando" archivo "$(basename "$archivo")" base "$base"
admin -c "DROP DATABASE IF EXISTS \"$nueva\" WITH (FORCE)" -c "CREATE DATABASE \"$nueva\""
if ! pg_restore --exit-on-error --single-transaction --no-password --dbname="$nueva" "$archivo"; then
  admin -c "DROP DATABASE IF EXISTS \"$nueva\""
  log error "la restauración falló: la base no cambió" archivo "$(basename "$archivo")" base "$base"
  exit 1
fi
if [ -f "$manifiesto" ]; then
  if ! diferencias=$(PGDATABASE=$nueva comparar_con_manifiesto "$manifiesto"); then
    printf '%s\n' "$diferencias" >&2
    log error "lo restaurado no coincide con el manifiesto: la base no cambió (queda «$nueva» para revisar)" \
      archivo "$(basename "$archivo")" base "$base"
    exit 1
  fi
else
  log warn "el volcado no tiene manifiesto: no se pudieron comparar las filas" archivo "$(basename "$archivo")"
fi

# El cambio de nombres: si alguien se conectó mientras tanto, se le corta.
if [ "$existe" = 1 ]; then
  admin -c "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = '$base'" >/dev/null
  admin -c "ALTER DATABASE \"$base\" RENAME TO \"$antes\""
fi
admin -c "ALTER DATABASE \"$nueva\" RENAME TO \"$base\""
log info "base restaurada" archivo "$(basename "$archivo")" base "$base" segundos $(( $(date +%s) - inicio )) \
  anterior "$([ "$existe" = 1 ] && echo "$antes" || echo ninguna)"
echo
echo "Listo. Ahora vuelva a desplegar en Dokploy (aplica las migraciones que falten y arranca la API y el worker)."
[ "$existe" = 1 ] && echo "Cuando todo esté bien, borre la anterior: DROP DATABASE \"$antes\";"
echo "Si se perdieron los comprobantes de anticipo, restáurelos también (docs/respaldos.md)."
