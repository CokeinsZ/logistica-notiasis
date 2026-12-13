#!/usr/bin/env bash
# Crea un .env de desarrollo a partir de .env.example, con contraseñas y clave de cifrado aleatorias.
# Si .env ya existe, solo le agrega lo que falte (la clave de cifrado de los tokens de Dropi y la contraseña del rol
# de los respaldos).
set -euo pipefail
cd "$(dirname "$0")/.."
clave() { openssl rand -hex 24 2>/dev/null || head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \n'; }
# 32 bytes en base64 (AES-256-GCM).
clave_cifrado() { openssl rand -base64 32 2>/dev/null || head -c 32 /dev/urandom | base64; }

if [ -f .env ]; then
  agregadas=0
  agregar() { # agregar <variable> <comentario> <valor>
    grep -Eq "^$1=.+" .env && return 0
    # Una línea vacía (de un .env.example copiado a mano) se reemplaza.
    sed -i "/^$1=\$/d" .env
    printf '\n# %s (agregada por infra/crear-env.sh).\n%s=%s\n' "$2" "$1" "$3" >> .env
    echo "Agregada a .env: $1."
    agregadas=1
  }
  agregar NOTIASIS_CLAVE_CIFRADO "Cifra los tokens de Dropi" "$(clave_cifrado)"
  agregar NOTIASIS_RESPALDO_PASSWORD "Rol de los respaldos" "$(clave)"
  [ "$agregadas" = 1 ] || echo ".env ya existe: no se toca."
  exit 0
fi
propietario=$(clave)
app=$(clave)
respaldo=$(clave)
cifrado=$(clave_cifrado)
sed -e "s|^POSTGRES_PASSWORD=.*|POSTGRES_PASSWORD=${propietario}|" \
    -e "s|^NOTIASIS_APP_PASSWORD=.*|NOTIASIS_APP_PASSWORD=${app}|" \
    -e "s|^NOTIASIS_RESPALDO_PASSWORD=.*|NOTIASIS_RESPALDO_PASSWORD=${respaldo}|" \
    -e "s|^NOTIASIS_CLAVE_CIFRADO=.*|NOTIASIS_CLAVE_CIFRADO=${cifrado}|" \
    -e "s|^NOTIASIS_ENTORNO=.*|NOTIASIS_ENTORNO=desarrollo|" \
    -e "s|^NOTIASIS_URL_PUBLICA=.*|NOTIASIS_URL_PUBLICA=http://localhost:8000|" \
    -e "s|^PRUEBAS_DATABASE_URL=.*|PRUEBAS_DATABASE_URL=postgres://notiasis_propietario:${propietario}@127.0.0.1:5432/notiasis|" \
    .env.example > .env
chmod 600 .env
echo "Creado .env de desarrollo con contraseñas y clave de cifrado aleatorias."
