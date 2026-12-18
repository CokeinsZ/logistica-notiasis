# Módulo `trabajos`

La cola de tareas en segundo plano que consume el worker (`notiasis worker`). Reglas en
[acceso-y-empresas.md §7](../../../docs/diseno/acceso-y-empresas.md).

| | |
|---|---|
| Tabla | `trabajos.trabajo`, con RLS. El worker la atiende en modo plataforma |
| Encolar | [`api::Trabajos`](src/api.rs), dentro de la transacción del caso de uso. Es idempotente: `clave_unica` (una sola vez) o `clave_activa` (a lo sumo una pendiente o en proceso) |
| Tomar | `FOR UPDATE SKIP LOCKED`, por prioridad y antigüedad. Varios workers no chocan |
| Fallas | Se reintenta con espera de 30 s, 1 min, 2 min… hasta 1 h. Al agotar `max_intentos` queda `fallido` |
| Abandonados | Lo que lleva más de 10 minutos en proceso vuelve a la cola |
| Mantenimiento (OPS-04) | `mantenimiento.limpiar` se planifica cada hora (idempotente). Borra sesiones, enlaces, trabajos y avisos viejos: cada módulo lo suyo |

Desde la fase 4 se suman los trabajos de Dropi (`dropi.sincronizar`, `dropi.probar_cuenta`), de los cortes
(`cortes.programados`), de los avisos de Mi día (`gestion.avisos`) y del recuento de oficinas
(`envios.revisar_oficinas`). Las pruebas están en `crates/app/tests/trabajos.rs`.
