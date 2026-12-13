# shellcheck shell=bash disable=SC2034  # se carga con `.`: las variables las usan los otros scripts
# OPS-02 · Lo que comparten los scripts de respaldo (se carga con `.`). Corren en la imagen `respaldo`
# (infra/docker/respaldo.Dockerfile) como el usuario 10001, el mismo de la API: así leen los comprobantes.
#
# Conexión (variables de libpq): PGHOST, PGDATABASE, PGUSER (notiasis_respaldo: solo lectura y sin seguridad por filas) y
# PGPASSWORD. Copia externa: NOTIASIS_RESPALDO_REMOTO («remoto:carpeta» de rclone, de tipo `crypt`) y
# NOTIASIS_RESPALDO_RCLONE_CONF_B64 (el rclone.conf en base64). Guía: docs/respaldos.md.

RESPALDOS=${NOTIASIS_RESPALDOS:-/respaldos}
HORA_DIR="$RESPALDOS/hora"
DIA_DIR="$RESPALDOS/dia"
# Espejo de los comprobantes; lo que se borra allá se mueve a archivos-borrados/<fecha> y se guarda GUARDAR_DIA días.
ARCHIVOS_DIR="$RESPALDOS/archivos"
BORRADOS_DIR="$RESPALDOS/archivos-borrados"
COMPROBANTES=${NOTIASIS_ARCHIVOS:-/datos/archivos}
# El resultado de cada respaldo y de cada prueba, en un volumen aparte que la API y el worker leen para avisar.
ESTADO=${NOTIASIS_ESTADO_RESPALDOS:-/datos/estado-respaldos/estado.json}
# Quedan los últimos 48 respaldos de hora y 30 del día (los de la copia externa, por edad: 48 horas y 30 días). Lo
# borrado de la base sigue en los respaldos a lo sumo esos 30 días (docs/politica-de-datos.md).
GUARDAR_HORA=${NOTIASIS_RESPALDO_GUARDAR_HORA:-48}
GUARDAR_DIA=${NOTIASIS_RESPALDO_GUARDAR_DIA:-30}
# El primer respaldo desde esta hora (de Bogotá) queda también como el del día.
HORA_DIARIA=${NOTIASIS_RESPALDO_HORA_DIARIA:-3}
REMOTO=${NOTIASIS_RESPALDO_REMOTO:-}

# Una línea JSON como las de la API y el worker: `log <nivel> <mensaje> [clave valor]…`.
log() {
  local nivel=$1 mensaje=$2
  shift 2
  local campos=(--arg timestamp "$(date -u +%Y-%m-%dT%H:%M:%S.%6NZ)" --arg level "${nivel^^}" --arg message "$mensaje")
  while [ $# -ge 2 ]; do
    campos+=(--arg "$1" "$2")
    shift 2
  done
  jq -cn "${campos[@]}" '$ARGS.named'
}

# Un solo respaldo, prueba o restauración a la vez (el bucle y alguien a mano).
con_candado() {
  mkdir -p "$RESPALDOS"
  exec 9>"$RESPALDOS/.candado"
  if ! flock -w 1800 9; then
    log error "otro respaldo lleva más de 30 minutos ocupando el candado"
    exit 1
  fi
}

# Escribe el rclone.conf de NOTIASIS_RESPALDO_RCLONE_CONF_B64 (solo para este usuario). La copia externa lleva datos de
# clientes: solo va a un remoto `crypt` (cifra el contenido y los nombres antes de subirlos).
preparar_rclone() {
  export RCLONE_CONFIG=${RCLONE_CONFIG:-/tmp/rclone.conf}
  if [ -n "${NOTIASIS_RESPALDO_RCLONE_CONF_B64:-}" ]; then
    (umask 077 && printf '%s' "$NOTIASIS_RESPALDO_RCLONE_CONF_B64" | base64 -d > "$RCLONE_CONFIG") || {
      echo "NOTIASIS_RESPALDO_RCLONE_CONF_B64 no es base64 válido"
      return 1
    }
  fi
  local nombre=${REMOTO%%:*} tipo
  tipo=$(rclone listremotes --long 2>/dev/null | awk -v n="$nombre:" '$1 == n {print $2}')
  if [ -z "$tipo" ]; then
    echo "el remoto «$nombre» no está en el rclone.conf de NOTIASIS_RESPALDO_RCLONE_CONF_B64"
    return 1
  fi
  if [ "$tipo" != "crypt" ]; then
    echo "el remoto «$nombre» es de tipo $tipo: la copia externa debe ir a un remoto crypt (docs/respaldos.md)"
    return 1
  fi
}

# Guarda en estado.json el resultado de `respaldo`, `remoto` o `prueba`: `registrar_estado <clave> <json>`. El JSON
# trae `ok` y `fin`; se conserva `ultimo_ok`, el fin de la última vez que salió bien.
registrar_estado() {
  local clave=$1 json=$2 actual="{}"
  mkdir -p "$(dirname "$ESTADO")"
  [ -s "$ESTADO" ] && actual=$(cat "$ESTADO")
  printf '%s' "$actual" | jq -S --arg k "$clave" --argjson v "$json" \
    '.[$k] = ($v + {ultimo_ok: (if $v.ok then $v.fin else (.[$k].ultimo_ok // null) end)})' > "$ESTADO.tmp" \
    && mv "$ESTADO.tmp" "$ESTADO"
}

# Quita un paso de estado.json (la copia externa, si ya no está configurada): `quitar_estado remoto`.
quitar_estado() {
  [ -s "$ESTADO" ] || return 0
  jq -S --arg k "$1" 'del(.[$k])' "$ESTADO" > "$ESTADO.tmp" && mv "$ESTADO.tmp" "$ESTADO"
}

# Lee un campo de estado.json (vacío si no está): `leer_estado .prueba.ultimo_ok`.
leer_estado() {
  [ -s "$ESTADO" ] && jq -r "$1 // empty" "$ESTADO" 2>/dev/null || true
}

ahora_iso() { date -u +%Y-%m-%dT%H:%M:%SZ; }

# La última línea de un error, sin saltos ni comillas raras, para el estado y el log.
resumir_error() { tr -d '\r' | grep -v '^\s*$' | tail -n 3 | tr '\n' ' ' | cut -c1-400; }

# El volcado más reciente (de hora o del día) o, con un nombre, dónde está: `ubicar_volcado [nombre]`.
ubicar_volcado() {
  local nombre=${1:-}
  if [ -z "$nombre" ]; then
    find "$HORA_DIR" "$DIA_DIR" -maxdepth 1 -name 'notiasis-*.dump' -printf '%T@ %p\n' 2>/dev/null | sort -n | tail -n 1 | cut -d' ' -f2-
  elif [ -f "$nombre" ]; then
    printf '%s\n' "$nombre"
  else
    local carpeta
    for carpeta in "$HORA_DIR" "$DIA_DIR"; do
      [ -f "$carpeta/$nombre" ] && { printf '%s\n' "$carpeta/$nombre"; return; }
      [ -f "$carpeta/$nombre.dump" ] && { printf '%s\n' "$carpeta/$nombre.dump"; return; }
    done
  fi
}

# Los conteos exactos de cada tabla, la última migración y la seguridad por filas, como JSON: se sacan con el volcado
# (en la misma instantánea) y se comparan al restaurar. Corre dentro de la transacción que la llama.
CONSULTA_CONTEOS="SELECT json_build_object(
  'migracion', (SELECT max(version) FROM public._sqlx_migrations),
  'politicas', (SELECT count(*) FROM pg_policy),
  'tablas_con_rls', (SELECT count(*) FROM pg_class WHERE relkind IN ('r', 'p') AND relrowsecurity),
  'tablas', (SELECT json_object_agg(t.nombre, t.filas ORDER BY t.nombre) FROM (
     SELECT format('%I.%I', table_schema, table_name) AS nombre,
            (xpath('/row/c/text()', query_to_xml(format('SELECT count(*) AS c FROM %I.%I', table_schema, table_name),
                                                 false, true, '')))[1]::text::bigint AS filas
     FROM information_schema.tables
     WHERE table_type = 'BASE TABLE' AND table_schema NOT IN ('pg_catalog', 'information_schema')) t))"

# Compara los conteos de la base a la que apunta libpq con el manifiesto del volcado. Sin diferencias no dice nada;
# con diferencias imprime solo nombres de tablas y números (nunca datos) y falla.
comparar_con_manifiesto() {
  local manifiesto=$1 conteos
  conteos=$(psql -X -q -At -v ON_ERROR_STOP=1 -c "$CONSULTA_CONTEOS") || return 1
  jq -n --argjson esperado "$(cat "$manifiesto")" --argjson obtenido "$conteos" -r '
    if $esperado == $obtenido then empty else
      ([$esperado, $obtenido] | map(del(.tablas)) | select(.[0] != .[1])
        | "migración y seguridad por filas: esperado \(.[0] | tojson), restaurado \(.[1] | tojson)"),
      (($esperado.tablas + $obtenido.tablas) | keys[] as $t
        | select($esperado.tablas[$t] != $obtenido.tablas[$t])
        | "\($t): \($esperado.tablas[$t] // "no está") en el volcado, \($obtenido.tablas[$t] // "no está") restauradas")
    end' | { if read -r primera; then printf '%s\n' "$primera"; cat; exit 1; fi; }
}

# Que toda tabla con empresa_id tenga la seguridad por filas activa (como backend/scripts/verificar-rls.sh).
tablas_sin_rls() {
  psql -X -q -At -v ON_ERROR_STOP=1 <<'SQL'
SELECT c.oid::regclass FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE c.relkind IN ('r', 'p') AND NOT c.relrowsecurity AND n.nspname NOT IN ('pg_catalog', 'information_schema')
  AND EXISTS (SELECT 1 FROM pg_attribute a WHERE a.attrelid = c.oid AND a.attname = 'empresa_id' AND NOT a.attisdropped);
SQL
}
