#!/bin/sh
# Rol de la aplicación: solo datos (sin DDL), sujeto a la seguridad por filas. Corre una sola vez,
# cuando se crea el volumen de la base. El dueño (POSTGRES_USER) lo usan solo las migraciones.
set -eu
psql -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" --dbname "$POSTGRES_DB" \
     -v clave="$NOTIASIS_APP_PASSWORD" -v base="$POSTGRES_DB" <<'SQL'
CREATE ROLE notiasis_app LOGIN PASSWORD :'clave' NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS;
GRANT CONNECT ON DATABASE :"base" TO notiasis_app;
SQL
