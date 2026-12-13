#!/usr/bin/env bash
# OPS-02 · Un respaldo. Lo corre el servicio `respaldo` al empezar cada hora; a mano: `respaldar`.
#
#   1. La base: `pg_dump` en formato custom y, de la misma instantánea, el manifiesto con las filas de cada tabla
#      (el .json de al lado): con él se comprueba cada restauración.
#   2. El primero desde las 03:00 (NOTIASIS_RESPALDO_HORA_DIARIA) queda también como el del día.
#   3. Los comprobantes de anticipo: espejo de /datos/archivos.
#   4. Se borran los viejos: quedan 48 de hora y 30 del día.
#   5. Si hay remoto (NOTIASIS_RESPALDO_REMOTO), la copia externa cifrada. Si falla, el respaldo local sigue valiendo y el
#      error queda aparte en el estado.
#
# Imprime líneas JSON sin datos personales: nombres de archivos, tamaños y conteos.
set -euo pipefail
# shellcheck source=comun.sh
. "${NOTIASIS_RESPALDO_LIB:-/usr/local/lib/notiasis-respaldo}/comun.sh"
con_candado

inicio=$(date +%s)
nombre="notiasis-$(date +%Y-%m-%dT%H%M)"
mkdir -p "$HORA_DIR" "$DIA_DIR" "$ARCHIVOS_DIR" "$BORRADOS_DIR"
parcial="$HORA_DIR/.$nombre"
errores=$(mktemp)
trap 'rm -f "$parcial".* "$errores"' EXIT

fallar() {
  local error
  error=$(resumir_error < "$errores")
  error=${error:-$1}
  log error "el respaldo falló" archivo "$nombre.dump" error "$error"
  registrar_estado respaldo "$(jq -cn --arg fin "$(ahora_iso)" --arg archivo "$nombre.dump" --arg error "$error" \
    '{ok: false, fin: $fin, archivo: $archivo, error: $error}')"
  exit 1
}

# 1. El volcado y su manifiesto, en una transacción de solo lectura: pg_dump usa la instantánea que ella exporta.
# El \! de psql no corta la transacción si falla: lo confirma el archivo .ok.
psql -X -q -At -v ON_ERROR_STOP=1 -v parcial="$parcial" -v manifiesto="$parcial.json" \
     -v conteos="$CONSULTA_CONTEOS" 2>>"$errores" <<'SQL' || fallar "psql no pudo leer la base"
BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY;
SELECT pg_export_snapshot() AS instantanea \gset
\setenv NOTIASIS_INSTANTANEA :instantanea
\setenv NOTIASIS_PARCIAL :parcial
\! pg_dump --format=custom --compress=zstd --snapshot="$NOTIASIS_INSTANTANEA" --file="$NOTIASIS_PARCIAL.dump" 2>>"$NOTIASIS_PARCIAL.err" && touch "$NOTIASIS_PARCIAL.ok"
\o :manifiesto
:conteos;
\o
COMMIT;
SQL
cat "$parcial.err" >> "$errores" 2>/dev/null || true
[ -f "$parcial.ok" ] || fallar "pg_dump no terminó"
jq -e '.tablas | length > 0' "$parcial.json" >/dev/null 2>>"$errores" || fallar "el manifiesto quedó vacío"
mv "$parcial.json" "$HORA_DIR/$nombre.json"
mv "$parcial.dump" "$HORA_DIR/$nombre.dump"
bytes=$(stat -c %s "$HORA_DIR/$nombre.dump")

# 2. El del día: el mismo archivo (un enlace duro, no ocupa más).
diario=""
if [ "$(date +%-H)" -ge "$HORA_DIARIA" ] && [ ! -e "$DIA_DIR/notiasis-$(date +%F).dump" ]; then
  diario="notiasis-$(date +%F)"
  ln -f "$HORA_DIR/$nombre.json" "$DIA_DIR/$diario.json" 2>/dev/null || cp -p "$HORA_DIR/$nombre.json" "$DIA_DIR/$diario.json"
  ln -f "$HORA_DIR/$nombre.dump" "$DIA_DIR/$diario.dump" 2>/dev/null || cp -p "$HORA_DIR/$nombre.dump" "$DIA_DIR/$diario.dump"
fi

# 3. Los comprobantes. Los que se están escribiendo (.parcial) no; lo borrado allá queda en archivos-borrados/<fecha>.
comprobantes=0
if [ -d "$COMPROBANTES" ]; then
  # 24: alguno se borró mientras se copiaba (queda para la próxima).
  rsync -a --delete --exclude='*.parcial' --backup --backup-dir="$BORRADOS_DIR/$(date +%F)" \
    "$COMPROBANTES/" "$ARCHIVOS_DIR/" 2>>"$errores" || [ $? -eq 24 ] || fallar "no se pudieron copiar los comprobantes"
  comprobantes=$(find "$ARCHIVOS_DIR" -type f | wc -l)
fi

# 4. Los viejos: los nombres llevan la fecha, así que el orden alfabético es el del tiempo.
podar() {
  local carpeta=$1 dejar=$2 viejo
  find "$carpeta" -maxdepth 1 -name 'notiasis-*.dump' -printf '%f\n' | sort -r | tail -n +$((dejar + 1)) |
    while read -r viejo; do rm -f "$carpeta/$viejo" "$carpeta/${viejo%.dump}.json"; done
}
podar "$HORA_DIR" "$GUARDAR_HORA"
podar "$DIA_DIR" "$GUARDAR_DIA"
limite=$(date -d "-$GUARDAR_DIA days" +%F)
for carpeta in "$BORRADOS_DIR"/*/; do
  if [ -d "$carpeta" ] && [[ "$(basename "$carpeta")" < "$limite" ]]; then rm -rf "$carpeta"; fi
done

segundos=$(( $(date +%s) - inicio ))
resumen=$(jq -c '{migracion, tablas: (.tablas | length), filas: ([.tablas[]] | add)}' "$HORA_DIR/$nombre.json")
registrar_estado respaldo "$(jq -cn --arg fin "$(ahora_iso)" --arg archivo "$nombre.dump" --arg diario "$diario" \
  --argjson bytes "$bytes" --argjson segundos "$segundos" --argjson comprobantes "$comprobantes" --argjson resumen "$resumen" \
  '{ok: true, fin: $fin, archivo: $archivo, del_dia: ($diario | if . == "" then null else . + ".dump" end), bytes: $bytes,
    segundos: $segundos, comprobantes: $comprobantes, error: null} + $resumen')"
log info "respaldo listo" archivo "$nombre.dump" bytes "$bytes" segundos "$segundos" \
  tablas "$(jq -r .tablas <<<"$resumen")" filas "$(jq -r .filas <<<"$resumen")" comprobantes "$comprobantes" \
  del_dia "${diario:-no}"

# 5. La copia externa. Los volcados no se reemplazan nunca (--ignore-existing): un servidor nuevo, con la base aún
# vacía, no pisa el del día de antes. Los comprobantes se sincronizan con lo borrado aparte, salvo si el espejo
# local está vacío (un servidor nuevo antes de restaurar). Sin copia externa configurada, el estado deja de
# mencionarla (si no, la operación avisaría que lleva días sin salir, OPS-03).
[ -n "$REMOTO" ] || { quitar_estado remoto; exit 0; }
: > "$errores"
inicio_remoto=$(date +%s)
copia_externa() {
  preparar_rclone >>"$errores" 2>&1 || return 1
  local rc=(rclone --config "$RCLONE_CONFIG" --log-level ERROR)
  # Las carpetas existen aunque aún no haya volcados del día (antes de la hora del diario): sin ellas, `delete` falla.
  "${rc[@]}" mkdir "$REMOTO/hora" && "${rc[@]}" mkdir "$REMOTO/dia" &&
    "${rc[@]}" copy --ignore-existing "$HORA_DIR" "$REMOTO/hora" --include 'notiasis-*' &&
    "${rc[@]}" copy --ignore-existing "$DIA_DIR" "$REMOTO/dia" --include 'notiasis-*' &&
    "${rc[@]}" delete --min-age "${GUARDAR_HORA}h" "$REMOTO/hora" &&
    "${rc[@]}" delete --min-age "${GUARDAR_DIA}d" "$REMOTO/dia" || return 1
  if [ "$comprobantes" -gt 0 ]; then
    "${rc[@]}" sync "$ARCHIVOS_DIR" "$REMOTO/archivos" --backup-dir "$REMOTO/archivos-borrados/$(date +%F)" || return 1
    local fecha
    for fecha in $("${rc[@]}" lsf --dirs-only "$REMOTO/archivos-borrados" 2>/dev/null); do
      fecha=${fecha%/}
      if [[ "$fecha" < "$limite" ]]; then "${rc[@]}" purge "$REMOTO/archivos-borrados/$fecha" || return 1; fi
    done
  fi
} 2>>"$errores"
if copia_externa; then
  registrar_estado remoto "$(jq -cn --arg fin "$(ahora_iso)" --argjson segundos $(( $(date +%s) - inicio_remoto )) \
    '{ok: true, fin: $fin, segundos: $segundos, error: null}')"
  log info "copia externa lista" remoto "${REMOTO%%:*}" segundos $(( $(date +%s) - inicio_remoto ))
else
  error=$(resumir_error < "$errores")
  registrar_estado remoto "$(jq -cn --arg fin "$(ahora_iso)" --arg error "${error:-rclone falló}" \
    '{ok: false, fin: $fin, error: $error}')"
  log error "la copia externa falló" remoto "${REMOTO%%:*}" error "${error:-rclone falló}"
  exit 2
fi
