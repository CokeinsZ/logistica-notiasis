#!/usr/bin/env bash
# OPS-02 · Trae de la copia externa los volcados y los comprobantes que no estén aquí (un servidor nuevo después de
# perder el anterior). No borra ni reemplaza nada local. Luego: `restaurar <volcado>` (docs/respaldos.md).
set -euo pipefail
# shellcheck source=comun.sh
. "${NOTIASIS_RESPALDO_LIB:-/usr/local/lib/notiasis-respaldo}/comun.sh"
[ -n "$REMOTO" ] || { echo "No hay copia externa: NOTIASIS_RESPALDO_REMOTO está vacía." >&2; exit 1; }
con_candado
preparar_rclone >&2 || exit 1
mkdir -p "$HORA_DIR" "$DIA_DIR" "$ARCHIVOS_DIR"
for carpeta in hora dia archivos; do
  rclone --config "$RCLONE_CONFIG" --log-level ERROR copy --ignore-existing "$REMOTO/$carpeta" "$RESPALDOS/$carpeta"
done
echo "Volcados disponibles (los más recientes al final):"
find "$HORA_DIR" "$DIA_DIR" -maxdepth 1 -name 'notiasis-*.dump' -printf '%TY-%Tm-%Td %TH:%TM  %f\n' | sort | tail -n 15
echo "Comprobantes en la copia: $(find "$ARCHIVOS_DIR" -type f | wc -l)"
