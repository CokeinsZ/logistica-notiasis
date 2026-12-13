# OPS-02 · El servicio de respaldos (infra/respaldo, docs/respaldos.md): pg_dump y pg_restore de PostgreSQL 18, la
# misma versión de la base (la prueba de restauración levanta además un servidor temporal), rsync para el espejo de
# los comprobantes, rclone para la copia externa cifrada y jq para el estado.
#
# Corre como el usuario 10001, el de la API: así lee los comprobantes (volumen `archivos`, carpeta 700).
FROM postgres:18
# Los volúmenes nuevos toman el dueño de estas carpetas (las mismas que en backend.Dockerfile).
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates jq rclone rsync \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10001 --create-home --home-dir /home/notiasis --shell /usr/sbin/nologin notiasis \
 && mkdir -p /respaldos /datos/archivos /datos/estado-respaldos \
 && chown notiasis /respaldos /datos/archivos /datos/estado-respaldos \
 && chmod 700 /respaldos /datos/archivos /datos/estado-respaldos
COPY infra/respaldo/comun.sh /usr/local/lib/notiasis-respaldo/comun.sh
COPY infra/respaldo/respaldar.sh /usr/local/bin/respaldar
COPY infra/respaldo/probar-restauracion.sh /usr/local/bin/probar-restauracion
COPY infra/respaldo/restaurar.sh /usr/local/bin/restaurar
COPY infra/respaldo/traer-copia-externa.sh /usr/local/bin/traer-copia-externa
COPY infra/respaldo/bucle.sh /usr/local/bin/bucle-respaldos
USER notiasis
WORKDIR /respaldos
# Las horas de los nombres y la del respaldo del día son de Bogotá.
ENV TZ=America/Bogota
ENTRYPOINT ["bucle-respaldos"]
