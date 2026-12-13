#!/usr/bin/env bash
# OPS-02 · El servicio `respaldo`. Cada minuto revisa si toca algo:
#   - un respaldo (`respaldar`) al empezar cada hora, y al arrancar si aún no hay uno de esta hora. Si falla, lo
#     reintenta a los 5 minutos;
#   - la prueba de restauración (`probar-restauracion`) con el volcado del día, si la última que salió bien tiene 7 días
#     o más. Si falla, la repite al día siguiente.
set -uo pipefail
# shellcheck source=comun.sh
. "${NOTIASIS_RESPALDO_LIB:-/usr/local/lib/notiasis-respaldo}/comun.sh"

trap 'log info "respaldos detenidos"; exit 0' TERM INT
log info "respaldos listos" cada "hora" del_dia "desde las $HORA_DIARIA:00" \
  guardar "$GUARDAR_HORA de hora y $GUARDAR_DIA del día" copia_externa "$([ -n "$REMOTO" ] && echo "${REMOTO%%:*}" || echo ninguna)"
[ -n "$REMOTO" ] || log warn "sin copia externa: si se pierde el servidor, se pierden los respaldos (NOTIASIS_RESPALDO_REMOTO)"

segundos_desde() { # segundos desde una fecha ISO de estado.json (muchos si no hay)
  local fecha=$1
  [ -n "$fecha" ] || { echo 999999999; return; }
  echo $(( $(date +%s) - $(date -d "$fecha" +%s 2>/dev/null || echo 0) ))
}

ultimo_fallo=0
while true; do
  if ! compgen -G "$HORA_DIR/notiasis-$(date +%Y-%m-%dT%H)*.dump" >/dev/null && [ $(( $(date +%s) - ultimo_fallo )) -ge 300 ]; then
    respaldar
    [ $? -eq 1 ] && ultimo_fallo=$(date +%s)
  fi
  del_dia="$DIA_DIR/notiasis-$(date +%F).dump"
  if [ -f "$del_dia" ] && [ "$(segundos_desde "$(leer_estado .prueba.ultimo_ok)")" -ge $(( 7 * 86400 - 3600 )) ] \
     && [ "$(segundos_desde "$(leer_estado .prueba.fin)")" -ge $(( 20 * 3600 )) ]; then
    probar-restauracion "$del_dia"
  fi
  sleep 60 &
  wait $!
done
