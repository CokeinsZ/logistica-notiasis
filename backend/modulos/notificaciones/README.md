# Módulo `notificaciones`

Avisos internos (NOT-05), cambios en vivo por SSE (NOT-04) y las plantillas de WhatsApp (NOT-01). La tabla de
mensajes salientes (`notificaciones.mensaje`) queda para más adelante; el correo (NOT-06) se descartó el
02/12/2026. Reglas en [acceso-y-empresas.md §6](../../../docs/diseno/acceso-y-empresas.md).

| | |
|---|---|
| Avisos | `notificaciones.aviso`: una fila por persona, con una clave para no repetirse. Cada quien ve y marca los suyos; solo la plataforma los borra (mantenimiento) |
| API para otros módulos | [`api::Avisos`](src/api.rs) y [`api::Eventos`](src/api.rs), dentro de su transacción (`pg_notify`: solo se entrega si se confirma). `NotificacionesEnMemoria` para las pruebas |
| Cambios en vivo | `CentralDeEventos` escucha `notiasis_eventos` (con reconexión) y reparte a las conexiones SSE. `GET /eventos?empresa=` solo entrega los de esa empresa (probado en `crates/app/tests/eventos_en_vivo.rs`) |
| Plantillas (fase 5) | `notificaciones.plantilla`: nombre único por empresa, mensaje de hasta 1.500 caracteres con `{variables}`, para qué aviso (1, 2 o cualquiera), con o sin anticipo y para qué productos del catálogo (`notificaciones.plantilla_producto`, desde el 13/12/2026: sale si alguna línea del pedido es uno de ellos; sin productos, en todos). Hasta 60 por empresa. Una `{variable}` que no existe no se guarda (el cliente la recibiría tal cual); `rellenar` deja como están las desconocidas de mensajes viejos. `api::plantillas_activas` (las de un contexto) y `api::rellenar` las usa `gestion` para el WhatsApp (NOT-02, NOT-03) |
| Exportación (EMP-19) | `api::exportar`: las plantillas en CSV. Los avisos no salen (son de cada persona y se borran solos) |
| Contexto (fase 8) | Cada plantilla es de `confirmacion` (Mi día; por omisión), `novedad` o `oficina` (el seguimiento de GES-18 y GES-19). Las de novedades no son de un aviso; solo las de confirmación van con o sin anticipo. `{novedad}` (lo que reporta la transportadora) va solo en las de novedades y `{oficina}` (la oficina elegida) solo en las de oficina: en otra, `422` en `mensaje` («{oficina} no va en esta plantilla: es de las de oficina.»). Las variables traen `solo_en` para que la pantalla muestre las de cada contexto |
| Rutas | `GET /avisos` · `POST /avisos/{id}/leido` · `GET /eventos` · `GET·POST /plantillas` (las activas para quien gestiona pedidos; todas, con su vista previa y las variables, para un administrador) · `PUT·DELETE /plantillas/{id}` (administrador) |
| Pantalla | Los avisos y los cambios en vivo, en el cascarón (`frontend/src/modulos/cascaron/`); las plantillas en `/app/plantillas` (`frontend/src/modulos/notificaciones/`), por contexto y con la vista previa mientras se escribe |
