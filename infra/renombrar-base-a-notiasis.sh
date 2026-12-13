#!/usr/bin/env bash
# Cambio de nombre del proyecto (13/12/2026): renombra, una sola vez, la base y los roles de una instalación
# creada con los nombres de antes (base `vj`; roles `vj_propietario`, `vj_app` y `vj_respaldo`) a los nuevos
# (`notiasis`, `notiasis_propietario`, `notiasis_app`, `notiasis_respaldo`). Los datos, los permisos y las
# contraseñas se conservan: PostgreSQL guarda los dueños y permisos por identificador, no por nombre, y las
# contraseñas SCRAM no dependen del nombre del rol (el guion se niega si alguna es MD5, que sí se perdería).
#
# Se corre en el servidor, con la API, el worker y los respaldos detenidos (nadie conectado a la base), y antes
# de desplegar la versión con el nombre nuevo. Pasos completos: docs/despliegue.md §9. Uso:
#   ./infra/renombrar-base-a-notiasis.sh <contenedor de la base>
# Si la base ya tiene los nombres nuevos, no hace nada.
set -euo pipefail

contenedor=${1:?Uso: $0 <contenedor de la base>}
temporal=notiasis_renombra

# psql dentro del contenedor, por el socket local (la imagen de postgres confía en él), contra la base `postgres`.
como() { docker exec -i "$contenedor" psql -X -q -At -v ON_ERROR_STOP=1 -U "$1" -d postgres; }
hay_rol() { [ "$(como "$1" <<<"SELECT 1" 2>/dev/null || true)" = 1 ]; }

if hay_rol notiasis_propietario && ! hay_rol vj_propietario; then
  echo "La base ya usa los nombres nuevos: no hay nada que hacer."
  exit 0
fi
hay_rol vj_propietario || { echo "No se encontró el rol vj_propietario en $contenedor." >&2; exit 1; }

conectados=$(como vj_propietario <<<"SELECT count(*) FROM pg_stat_activity WHERE datname = 'vj'")
if [ "$conectados" != 0 ]; then
  echo "Hay $conectados conexiones a la base vj. Detenga la API, el worker y los respaldos y vuelva a correrlo:" >&2
  como vj_propietario <<<"SELECT DISTINCT coalesce(nullif(application_name, ''), usename) FROM pg_stat_activity WHERE datname = 'vj'" >&2
  exit 1
fi

md5=$(como vj_propietario <<<"SELECT count(*) FROM pg_authid WHERE rolname IN ('vj_propietario', 'vj_app', 'vj_respaldo') AND rolpassword LIKE 'md5%'")
if [ "$md5" != 0 ]; then
  echo "Hay contraseñas MD5: al renombrar se borrarían. Cámbielas a SCRAM antes (ALTER ROLE … PASSWORD …)." >&2
  exit 1
fi

# Un rol no se puede renombrar a sí mismo ni la base en la que se está: lo hace un superusuario de paso.
limpiar() {
  for dueno in notiasis_propietario vj_propietario; do
    if hay_rol "$dueno"; then como "$dueno" <<<"DROP ROLE IF EXISTS $temporal" || true; return; fi
  done
}
trap limpiar EXIT
como vj_propietario <<<"CREATE ROLE $temporal SUPERUSER LOGIN"

como "$temporal" <<'SQL'
ALTER DATABASE vj RENAME TO notiasis;
ALTER ROLE vj_propietario RENAME TO notiasis_propietario;
ALTER ROLE vj_app RENAME TO notiasis_app;
DO $$
BEGIN
  IF EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'vj_respaldo') THEN
    ALTER ROLE vj_respaldo RENAME TO notiasis_respaldo;
  END IF;
END $$;
SQL

echo "Listo: base notiasis; roles notiasis_propietario, notiasis_app y notiasis_respaldo."
