#!/usr/bin/env bash
# Prueba de carga (plan §4.10), solo en local: nunca contra producción.
#
# Levanta un proyecto aparte (notiasis-carga) con la imagen de `make dev`, crea cinco empresas, siembra dos años de pedidos
# en cuatro (infra/carga/datos.sql) y mide la API con varias personas por empresa a la vez, primero solas y después con
# la quinta trayendo su historial de Dropi del simulador (infra/carga/carga.mjs). Al terminar borra el proyecto y sus
# volúmenes (CONSERVAR=1 lo deja arriba para mirarlo; se baja con
# `docker compose -p notiasis-carga -f docker-compose.yml -f infra/carga/docker-compose.carga.yml down -v`).
set -euo pipefail
cd "$(dirname "$0")/../.."

PROYECTO=notiasis-carga
URL=http://127.0.0.1:8100
CLAVE='carga.Prueba-2026'

compose() { docker compose -p "$PROYECTO" -f docker-compose.yml -f infra/carga/docker-compose.carga.yml "$@"; }
bajar() { [ "${CONSERVAR:-}" = 1 ] || compose down -v --remove-orphans >/dev/null 2>&1 || true; }

docker image inspect "notiasis-backend:${VERSION:-local}" >/dev/null 2>&1 \
  || { echo "Falta la imagen notiasis-backend:${VERSION:-local}: corra make dev primero." >&2; exit 1; }
trap bajar EXIT
echo "· Levantando $PROYECTO (base, migraciones, API, worker y simulador de Dropi)"
compose up -d db api worker dropi-simulador >/dev/null
for _ in $(seq 120); do
  curl -fsS "$URL/api/salud/lista" >/dev/null 2>&1 && break
  sleep 1
done
curl -fsS "$URL/api/salud/lista" >/dev/null || { compose logs --tail 50 >&2; echo "La API no quedó lista" >&2; exit 1; }

echo "· Creando las empresas «Carga A» a «Carga E» con sus dueñas"
for letra in a b c d e; do
  salida=$(compose exec -T api /app/notiasis crear-empresa "Carga ${letra^^}" "duena-$letra" "Dueña ${letra^^}")
  codigo=$(grep -oE '#[A-Za-z0-9_-]{43}' <<<"$salida" | head -1 | tr -d '#')
  curl -fsS -X POST "$URL/api/v1/auth/enlace" -H 'content-type: application/json' \
    -d "{\"codigo\":\"$codigo\",\"contrasena\":\"$CLAVE\"}" >/dev/null
done

echo "· Sembrando dos años de pedidos (unos minutos)"
inicio=$SECONDS
compose exec -T db psql -q -v ON_ERROR_STOP=1 -U notiasis_propietario -d notiasis < infra/carga/datos.sql
echo "  listo en $((SECONDS - inicio)) s"

node infra/carga/carga.mjs "$URL" "$CLAVE"
