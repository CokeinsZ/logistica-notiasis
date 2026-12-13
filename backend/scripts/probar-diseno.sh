#!/usr/bin/env bash
# Aplica el diseño completo (docs/diseno/esquema.sql) en una base temporal y corre sus pruebas
# (docs/diseno/pruebas-esquema.sql). Usa la base de `make dev`.
set -euo pipefail
cd "$(dirname "$0")/../.."
psql() { docker compose exec -T db psql -v ON_ERROR_STOP=1 -U notiasis_propietario "$@"; }
psql -d postgres -q -c 'DROP DATABASE IF EXISTS notiasis_diseno WITH (FORCE)' -c 'CREATE DATABASE notiasis_diseno'
trap "psql -d postgres -q -c 'DROP DATABASE IF EXISTS notiasis_diseno WITH (FORCE)' >/dev/null" EXIT
psql -d notiasis_diseno -q < docs/diseno/esquema.sql
salida=$(psql -d notiasis_diseno < docs/diseno/pruebas-esquema.sql 2>&1) || { echo "$salida"; exit 1; }
echo "$salida" | grep -E 'ok ·|pasaron' | sed -E 's/^.*NOTICE: +//'
