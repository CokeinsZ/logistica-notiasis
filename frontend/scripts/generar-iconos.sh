#!/usr/bin/env bash
# OPS-05 · Los íconos de la app instalable (public/iconos), con el diseño del favicon: «LN» en blanco sobre el rojo
# del encabezado. El texto se convierte en trazos (usvg) para que no dependa de las fuentes de quien los genera.
# Necesita resvg y usvg (https://github.com/linebender/resvg) y la fuente Liberation Sans. Uso:
#   ./scripts/generar-iconos.sh
set -euo pipefail
cd "$(dirname "$0")/.."
destino=public/iconos
temporal=$(mktemp -d)
trap 'rm -rf "$temporal"' EXIT
mkdir -p "$destino"

# $1: nombre; $2: lado; $3: radio de las esquinas (0: a sangre, para «maskable» y el iPhone, que las recortan);
# $4: tamaño de la letra; $5: línea base.
icono() {
  cat > "$temporal/$1.svg" <<SVG
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 $2 $2" width="$2" height="$2">
  <rect width="$2" height="$2" rx="$3" fill="#c00000"/>
  <text x="$(($2 / 2))" y="$5" font-family="Liberation Sans" font-size="$4" font-weight="700"
        text-anchor="middle" fill="#ffffff">LN</text>
</svg>
SVG
  usvg "$temporal/$1.svg" "$temporal/$1-trazos.svg"
  resvg "$temporal/$1-trazos.svg" "$destino/$1.png"
}

# Como el favicon (32 px: esquinas de 7, letra de 14 y base en 21,5), a 192 y 512.
icono notiasis-192 192 42 84 129
icono notiasis-512 512 112 224 344
# «maskable»: lo importante cabe en el círculo central del 80 %.
icono notiasis-mascara-512 512 0 200 328
# El iPhone (apple-touch-icon) redondea las esquinas por su cuenta.
icono notiasis-180 180 0 76 117
echo "Listo: $destino"
