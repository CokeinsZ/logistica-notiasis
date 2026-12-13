#!/usr/bin/env bash
# OPS-02 · Prueba los respaldos contra `make dev` (make respaldo-pruebas): sacar uno, la prueba de restauración (y que
# detecte un manifiesto que no coincide), `restaurar` en una base aparte (nueva y reemplazando otra), la copia externa
# a un remoto crypt de prueba y traerla de vuelta, que rechace un remoto sin cifrar y que el rol no pueda escribir.
# No toca la base `notiasis` ni la copia externa de verdad.
set -euo pipefail
cd "$(dirname "$0")/../.."
POSTGRES_PASSWORD=${POSTGRES_PASSWORD:-$(grep -E '^POSTGRES_PASSWORD=' .env | cut -d= -f2-)}
en() { # en [-e VARIABLE=valor…] comando…: en el contenedor `respaldo`
  local opciones=()
  while [ "${1:-}" = -e ]; do
    opciones+=("$1" "$2")
    shift 2
  done
  docker compose exec -T "${opciones[@]}" respaldo "$@"
}
fallo() { echo "FALLO · $*" >&2; exit 1; }
estado() { en jq -r "$1" /datos/estado-respaldos/estado.json; }
como_dueno=(-e PGUSER=notiasis_propietario -e "PGPASSWORD=$POSTGRES_PASSWORD")
limpiar() {
  en "${como_dueno[@]}" psql -X -q -At -d postgres -c \
    "SELECT format('DROP DATABASE %I WITH (FORCE);', datname) FROM pg_database WHERE datname LIKE 'notiasis\_prueba\_restaurar%'" \
    | en "${como_dueno[@]}" psql -X -q -d postgres >/dev/null 2>&1 || true
  en sh -c 'rm -rf /tmp/prueba-* /tmp/rclone.conf; f=/datos/estado-respaldos/estado.json
            [ -s "$f" ] && jq "del(.remoto)" "$f" > /tmp/estado && cat /tmp/estado > "$f" && rm /tmp/estado' || true
}
trap limpiar EXIT

echo "· un respaldo"
en respaldar >/dev/null || fallo "respaldar"
[ "$(estado .respaldo.ok)" = true ] || fallo "el estado no dice que el respaldo salió bien"
archivo=$(estado .respaldo.archivo)
filas=$(estado .respaldo.filas)
[ "$filas" -gt 0 ] || fallo "el manifiesto no contó filas"
en test -s "/respaldos/hora/${archivo%.dump}.json" || fallo "falta el manifiesto de $archivo"

echo "· la prueba de restauración"
en probar-restauracion "$archivo" >/dev/null || fallo "probar-restauracion con $archivo"
[ "$(estado .prueba.ok)" = true ] || fallo "el estado no dice que la prueba salió bien"

echo "· la prueba de restauración detecta un manifiesto que no coincide"
en sh -c "mkdir -p /tmp/prueba-manifiesto && cp /respaldos/hora/$archivo /tmp/prueba-manifiesto/notiasis-prueba.dump &&
          jq '.tablas[\"identidad.usuario\"] += 1' /respaldos/hora/${archivo%.dump}.json > /tmp/prueba-manifiesto/notiasis-prueba.json"
if en probar-restauracion /tmp/prueba-manifiesto/notiasis-prueba.dump >/dev/null; then fallo "aceptó un manifiesto distinto"; fi
[ "$(estado .prueba.ok)" = false ] || fallo "el estado no registró la prueba fallida"
grep -q 'identidad.usuario' <<<"$(estado .prueba.error)" || fallo "el error no dice qué tabla no coincide"
[ -n "$(estado .prueba.ultimo_ok)" ] || fallo "se perdió la fecha de la última prueba buena"
en probar-restauracion "$archivo" >/dev/null || fallo "probar-restauracion después del fallo"

echo "· restaurar en una base nueva y luego reemplazándola"
en "${como_dueno[@]}" restaurar "${archivo%.dump}" --base notiasis_prueba_restaurar --si >/dev/null || fallo "restaurar (nueva)"
en "${como_dueno[@]}" restaurar "$archivo" --base notiasis_prueba_restaurar --si >/dev/null || fallo "restaurar (reemplazo)"
bases=$(en "${como_dueno[@]}" psql -X -At -d postgres -c \
  "SELECT string_agg(datname, ' ' ORDER BY datname) FROM pg_database WHERE datname LIKE 'notiasis\_prueba\_restaurar%'")
[[ "$bases" =~ ^notiasis_prueba_restaurar\ notiasis_prueba_restaurar_antes_[0-9]{14}$ ]] || fallo "bases después de restaurar: $bases"
restauradas=$(en "${como_dueno[@]}" psql -X -At -d notiasis_prueba_restaurar -c 'SELECT count(*) FROM identidad.usuario')
esperadas=$(en jq '.tablas["identidad.usuario"]' "/respaldos/hora/${archivo%.dump}.json")
[ "$restauradas" = "$esperadas" ] || fallo "usuarios restaurados: $restauradas, en el manifiesto: $esperadas"
if en restaurar "$archivo" --base notiasis_prueba_restaurar --si >/dev/null 2>&1; then fallo "restauró sin el rol dueño"; fi

echo "· copia externa cifrada y traerla de vuelta"
conf=$(en sh -c 'printf "[cifrado]\ntype = crypt\nremote = /tmp/prueba-remoto\npassword = %s\n" "$(rclone obscure prueba)" | base64 -w0')
remoto=(-e NOTIASIS_RESPALDO_REMOTO=cifrado:copia -e "NOTIASIS_RESPALDO_RCLONE_CONF_B64=$conf")
en "${remoto[@]}" respaldar >/dev/null || fallo "respaldar con copia externa"
[ "$(estado .remoto.ok)" = true ] || fallo "el estado no dice que la copia externa salió bien"
afuera=$(en "${remoto[@]}" sh -c 'printf "%s" "$NOTIASIS_RESPALDO_RCLONE_CONF_B64" | base64 -d > /tmp/prueba-conf &&
                                 rclone --config /tmp/prueba-conf lsf cifrado:copia/hora')
grep -q '^notiasis-.*\.dump$' <<<"$afuera" || fallo "el volcado no está en la copia externa"
if grep -q 'notiasis-' <<<"$(en find /tmp/prueba-remoto -type f)"; then fallo "los nombres no van cifrados"; fi
en "${remoto[@]}" -e NOTIASIS_RESPALDOS=/tmp/prueba-traida traer-copia-externa >/dev/null || fallo "traer-copia-externa"
en sh -c 'ls /tmp/prueba-traida/hora/notiasis-*.dump' >/dev/null || fallo "no trajo los volcados"

echo "· rechaza una copia externa sin cifrar"
plano=$(printf '[plano]\ntype = local\n' | base64 -w0)
codigo=0
en -e NOTIASIS_RESPALDO_REMOTO=plano:/tmp/prueba-plano -e "NOTIASIS_RESPALDO_RCLONE_CONF_B64=$plano" respaldar >/dev/null 2>&1 || codigo=$?
[ "$codigo" = 2 ] || fallo "con un remoto sin cifrar terminó con $codigo (se esperaba 2)"
[ "$(estado .remoto.ok)" = false ] || fallo "el estado no registró el rechazo"
grep -q crypt <<<"$(estado .remoto.error)" || fallo "el estado no explica el rechazo"
if en test -e /tmp/prueba-plano; then fallo "subió algo sin cifrar"; fi
en respaldar >/dev/null || fallo "respaldar sin copia externa"
[ "$(estado .remoto)" = null ] || fallo "sin copia externa configurada, el estado aún la menciona"

echo "· el rol de los respaldos no escribe"
if en psql -X -q -c 'DELETE FROM identidad.sesion' >/dev/null 2>&1; then fallo "notiasis_respaldo pudo borrar"; fi
if en psql -X -q -c 'BEGIN READ WRITE; DELETE FROM identidad.sesion; ROLLBACK' >/dev/null 2>&1; then
  fallo "notiasis_respaldo pudo borrar en una transacción de escritura"
fi

echo "ok · respaldo de $filas filas, restauración probada, restaurar, copia externa cifrada y rol de solo lectura"
