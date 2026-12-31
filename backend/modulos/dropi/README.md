# Módulo `dropi`

Las cuentas de Dropi de cada empresa y la sincronización de sus pedidos (DRO-01 a DRO-14). Es la **capa
anticorrupción**: lo que trae Dropi se traduce aquí y se registra en [`pedidos`](../pedidos/README.md), que no
conoce Dropi.

Sigue la plantilla de [`envios`](../envios/README.md): capas, reglas y cómo agregar un caso de uso. El diseño de
la sincronización está en el [ADR 0006](../../../docs/decisiones/0006-sincronizacion-dropi.md) (con
[cómo quedó](../../../docs/decisiones/0006-sincronizacion-dropi.md#cómo-quedó-en-la-fase-4)) y la API de Dropi,
en [integracion-dropi.md](../../../docs/diseno/integracion-dropi.md).

## Qué tiene

| | |
|---|---|
| Esquema | `pais` (compartido, [ADR 0014](../../../docs/decisiones/0014-varios-paises.md)), `cuenta`, `ejecucion`, `conciliacion`, `refresco` |
| Casos de uso | `aplicacion/mod.rs`: cuentas (conectar, editar, probar el token), estado de la sincronización, últimas vueltas, pedir una sincronización o un pedido |
| Worker | `infraestructura/planificador.rs` (cada 30 s), `manejadores.rs` (`dropi.sincronizar`, `dropi.probar_cuenta`), `sincronizador.rs` (una vuelta; desde la fase 11, con la estrategia «detalle»), `limitador.rs`, `cliente.rs` (HTTP) y `traduccion.rs` (JSON de Dropi → `pedidos::api::PedidoRecibido`, también el costo, el recaudo y la ganancia) |
| Rutas | `GET /dropi/paises` · `GET·POST /dropi/cuentas` · `PUT /dropi/cuentas/{id}` · `POST /dropi/cuentas/{id}/prueba` · `GET /dropi/estado` · `GET /dropi/ejecuciones` · `POST /dropi/sincronizaciones` · `POST /pedidos/{id}/refresco` |
| Exportación (EMP-19) | `api::exportar`: las cuentas en CSV, sin el token cifrado ni la versión de su clave. Las vueltas, conciliaciones y refrescos no salen (son registros técnicos) |
| Pantalla | `frontend/src/modulos/dropi/`, en `/app/dropi` (asistente de conexión, cuentas y estado) y el botón «Traer de Dropi» (en Mi día, «Por pasar a Dropi», novedades y oficina, pedidos, el tablero y Dropi) |
| Simulador | `simulador.rs` (DRO-12): `notiasis simulador-dropi`, el servicio `dropi-simulador` de `make dev` (también en `127.0.0.1:8090`) y las pruebas. `POST /simulador/pedidos/{id}/estado` (no es de Dropi) cambia el estado de un pedido como si alguien lo confirmara en dropi.co: lo usan las E2E de la fase 5. Desde la fase 11 manda también el dinero como Dropi: el costo (`sale_price`, el 40 % del precio), el recaudo y, en el pedido completo, la ganancia de la tienda, el costo del pedido y la comisión. Desde la fase 12, las novedades: en dos de cada tres pedidos del recorrido con novedad, se soluciona («NOVEDAD SOLUCIONADA») y se entrega, o se soluciona, vuelve a novedad y se devuelve; cada novedad trae uno de 8 textos (7 de Dropi y uno libre que ninguna regla reconoce) y el pedido completo, el de cada una en su historial |
| Consola | `notiasis rotar-clave-dropi` vuelve a cifrar los tokens con una clave nueva ([ADR 0009](../../../docs/decisiones/0009-tokens-dropi-cifrados.md)) |

Quién puede qué:

- **Administrador**: conecta y edita cuentas, prueba tokens, concilia los últimos 7 días y recarga el historial.
- **`ver_pedidos` o `gestionar_pedidos`**: ve el estado de la sincronización y las últimas vueltas, y pide
  «Traer de Dropi».
- **`gestionar_pedidos`**: pide «Actualizar de Dropi» en un pedido.

## Reglas propias

1. **Solo el worker habla con Dropi.** La API encola trabajos (uno activo por cuenta) y responde de inmediato.
   Las pantallas se enteran por el tema `dropi` de los eventos en vivo.
2. **El token nunca sale**:
   - se guarda cifrado con AES-256-GCM y el dato asociado «empresa:cuenta»;
   - en memoria va en un `Secreto`;
   - la API y la auditoría muestran solo sus últimos 4 caracteres.
3. **La URL de Dropi sale del país de la cuenta**, nunca de lo que escribe una persona. `NOTIASIS_DROPI_URL` la cambia
   solo en desarrollo (por la del simulador).
4. **Nunca más de 30 de 50** peticiones por minuto y cuenta, ni más del tope global. El límite vive en la memoria
   del worker, que tiene una sola réplica. Las vueltas se turnan con un presupuesto de páginas y tiempo.
5. **Un pedido se retira por dos caminos**:
   - **Por lista**, un día completo o nada: solo si se recorrió entero su día de creación y Dropi trajo al menos
     el 70 % de lo guardado (`pedidos::api::retirar_ausentes`).
   - **Uno por uno**: si `GET /myorders/{id}` responde que no existe (`pedidos::api::retirar`). Así se le
     pregunta a Dropi por los ausentes que la regla del 70 % no deja retirar y por los que guardamos como
     pendientes y ya no salen en la lista de pendientes. Esos van a `dropi.refresco` sin autor; cada vuelta trae
     hasta 20, primero los que pidió una persona.

   Al cambiarle la transportadora a un pedido, Dropi crea otro (otro número, la misma fecha de creación) y borra
   el viejo. El 15/12/2026 se cambiaron tantos que la regla del 70 % dejó 103 viejos como pendientes.
6. **Fallas**:
   - cinco seguidas pausan la cuenta 15 minutos;
   - un `401` la detiene hasta que le pongan otro token;
   - en los dos casos se avisa a los administradores con `notificaciones.avisar`.
7. **Países habilitados: Colombia y Guatemala** (desde el 09/12/2026, migración `20261209210000_dropi__guatemala`;
   [ADR 0014](../../../docs/decisiones/0014-varios-paises.md#cómo-quedó-al-habilitar-guatemala)). Antes de agregar
   otro a `dropi.pais`, confirmar con un token real de ese país su URL, la zona de sus fechas, sus decimales y sus
   estados. Los productos ya son por país (`productos.id_externo` lleva el país en su llave).
8. **La tienda de trabajo** (EMP-22): cada cuenta es una tienda (su `fuente_id`). Con una tienda elegida arriba
   (`X-Notiasis-Tienda`), el estado de la sincronización trae solo su cuenta y sus conciliaciones, y «Traer de
   Dropi» sin una cuenta pedida trae solo la suya. Las cuentas (para conectarlas y editarlas) y las últimas vueltas
   de una cuenta pedida no cambian con la tienda.

9. **El detalle** (DIN-03, fase 11): la estrategia «detalle» pide el pedido completo (`GET /myorders/{id}`) de los
   que lo necesitan (lo decide `pedidos`): su ganancia exacta (`dropshipper_amount_to_win`), la comisión y el costo
   del día del pedido (`supplier_price`). Corre cada 2 minutos mientras haya pedidos que lo necesiten
   (`dropi.cuenta.detalles_pendientes`, que se anota al terminar cada vuelta) y siempre al final de la vuelta. Usa
   solo lo que sobra del límite: a lo sumo 20 pedidos y 30 segundos por vuelta, y para si en la ventana quedan 10
   peticiones libres o menos; nunca espera turno. Una vuelta que pidió una persona no la corre. Si Dropi dice que el
   pedido no existe, se retira, como en los refrescos (regla 5); si responde algo raro, el pedido queda anotado sin
   ganancia exacta (no se vuelve a pedir hasta que termine en otro grupo); sin token o sin Dropi, se corta la vuelta
   como cualquier otra. Las ganancias que llegan sin que el pedido cambie se avisan a las pantallas una sola vez, al
   final de la vuelta (también si se cortó).
10. **Las novedades** (NOV-01, fase 12): la traducción entrega a `pedidos` el historial del pedido completo (cada
    entrada de `history` con su estado, su hora y su `novedad_servientrega`) y marca los estados que solucionan una
    novedad (los que dicen «SOLUCIONADA»: «NOVEDAD SOLUCIONADA»); `pedidos` arma con eso las novedades y los momentos
    exactos (LOG-02: cuándo se confirmó, salió, se entregó y se devolvió). El detalle se pide también, una vez, para los
    pedidos que se pidieron antes de que se guardaran los momentos (31/12/2026).
11. **Desde cuándo están todos los pedidos** (LOG-05, 31/12/2026): `dropi.cuenta.completa_desde` empieza el día en que se
    conecta la cuenta y retrocede con el historial (DRO-05). Recargar el historial no lo mueve: esos pedidos siguen ahí.
    `app` lo lee con `api::completas_desde` para que la logística avise si compara con días que no se trajeron.

## Pruebas

```bash
cargo test -p dropi                     # dominio (calendario, límite, recorrido, fallas), traducción con los
                                        # ejemplos anonimizados, cifrado, simulador y casos de uso con dobles
cargo test -p app --test dropi          # con PostgreSQL y el simulador: tres empresas a la vez sin pasar el tope,
                                        # paginación inestable, token aislado, pausas, conciliación, reinicio y el
                                        # detalle (la ganancia exacta con lo que sobra del límite)
```
