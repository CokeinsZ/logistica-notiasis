# Módulo `gestion`

Mi día y el trabajo de confirmar pedidos (fase 5): gestiones (avisos, programados y marcas), la atribución de
cada salida de pendiente, notas con etiquetas, anticipos con su comprobante, la ficha con su línea de tiempo,
el WhatsApp con plantillas y la bandeja «Por pasar a Dropi» (GES-01 a GES-13, GES-17, GES-20, CFG-03, NOT-02,
NOT-03). En la fase 8, quién trabaja cada pedido: la cartera de cada persona (las cuentas o los países que
atiende, a pedido del usuario el 09/12/2026), la toma «lo estoy gestionando» (GES-15), el reparto (GES-16), la
asignación a mano, los motivos de cancelación (CFG-04, GES-06), las alertas configurables (GES-14) y el
seguimiento de los pedidos en novedad (GES-18) y en oficina (GES-19), con las oficinas de la ciudad del cliente
(ENV-08, de `envios`). En la ficha, también la transportadora que la empresa recomienda para el pedido (ENV-12, de
`envios`).

Sigue la plantilla de [`envios`](../envios/README.md): capas, reglas y cómo agregar un caso de uso.

## Qué tiene

| | |
|---|---|
| Esquema | `gestion` (la de confirmación: aviso 1, aviso 2, programado, confirmado, cancelado; la de seguimiento, con `proceso` `novedad` u `oficina`: contactado, sin respuesta, programado, solucionado, devolución pedida y, en oficina, aviso 1 y 2), `atribucion` (una por salida de pendiente), `nota` y `nota_etiqueta`, `etiqueta`, `anticipo`, `cartera` (un país o una cuenta por fila), `asignacion` (una por pedido: toma, reparto o manual), `motivo` (los de cancelación, con `version`). Vistas publicadas para `reportes`: `v_gestion`, `v_atribucion` y `v_motivo` |
| Fachada (`api.rs`) | `atribuir`: la llama `pedidos::api::registrar` (por el puerto `AlCambiarEstado` que arma `crates/app/src/reacciones.rs`) en la misma transacción en que llega una salida de pendiente; también quita las asignaciones de esos pedidos. `avisar`: el trabajo `gestion.avisos` del worker. Para el [borrado mensual](../../../docs/borrado-mensual.md): `borrar_de_pedidos` (gestiones, notas, anticipos, atribuciones y asignaciones de esos pedidos) y `comprobantes_en_uso`. EMP-19: `exportar` (motivos, etiquetas, gestiones, notas, atribuciones, anticipos, carteras y asignaciones en CSV). |
| Casos de uso | `aplicacion/mi_dia.rs` (Mi día y la bandeja), `gestiones.rs` (registrar y anular), `atribucion.rs`, `ficha.rs` (ficha y WhatsApp), `seguimiento.rs` (la lista de novedades y oficina, registrar y anular; las reglas, en `dominio/seguimiento.rs`), `notas.rs` (notas y etiquetas), `motivos.rs` (los motivos y el que pide cancelar), `anticipos.rs`, `avisos.rs`, `reparto.rs` (carteras, toma, reparto y asignación a mano; las reglas, en `dominio/asignacion.rs`) |
| Otros módulos | Por sus `api.rs` (`infraestructura/otros_modulos.rs`): pedidos (también sus fuentes: las cuentas de la cartera, los pedidos de una tienda con `de_la_fuente`, y los pedidos en novedad u oficina con desde cuándo), productos (precio vigente), clientes (celular), configuración (ajustes y zona), notificaciones (plantillas de cada proceso y avisos) y envíos (las oficinas de la ciudad del pedido). Los nombres del equipo, por el puerto `Equipo` (empresas); el enlace del comprobante, por `archivos::api::Enlaces` |
| Worker | `gestion.avisos` cada 5 minutos (clave por bloque de 5 minutos): recorre las empresas activas, cada una en su transacción; si una falla, sigue con las demás |
| Rutas | `GET /mi-dia?ver=&filtro=&color=&producto=&q=` · `GET /por-pasar-a-dropi` · `POST /pedidos/{id}/gestiones` · `DELETE /gestiones/{id}` · `GET /pedidos/{id}/gestion` · `GET /pedidos/{id}/whatsapp?aviso=&anticipo=&proceso=&oficina=` · `GET /seguimiento?proceso=&q=` · `POST /pedidos/{id}/seguimientos` · `POST /pedidos/{id}/notas` · `DELETE /notas/{id}` · `GET·POST /etiquetas` · `PUT·DELETE /etiquetas/{id}` · `GET·POST /motivos` · `PUT·DELETE /motivos/{id}` · `POST /pedidos/{id}/anticipos` · `DELETE /anticipos/{id}` · `GET·POST·DELETE /reparto` · `PUT /reparto/carteras/{usuario}` · `POST·DELETE /pedidos/{id}/toma` · `PUT /pedidos/{id}/asignacion` |
| Pantalla | `frontend/src/modulos/gestion/`: Mi día en `/app/mi-dia` (la de entrada de quien gestiona pedidos), «Por pasar a Dropi» en `/app/por-pasar`, la ficha de gestión (también desde la búsqueda de `/app/pedidos`), las etiquetas en `/app/etiquetas`, los motivos en `/app/motivos`, el reparto en `/app/reparto` y «Novedades y oficina» en `/app/seguimiento` (la de entrada de quien solo sigue novedades) |

Quién puede qué:

- **`gestionar_pedidos`**: Mi día, la bandeja, registrar gestiones, notas y anticipos, el WhatsApp. Ve nombre,
  celular, dirección y total de los pedidos (los necesita para llamar y cobrar).
- **`ver_pedidos` sin `gestionar_pedidos`**: solo la ficha de gestión, con los datos del cliente si tiene
  `ver_clientes` y los montos si tiene `ver_valores`.
- **`gestionar_seguimiento`**: «Novedades y oficina», registrar sus gestiones y el WhatsApp de novedades y de
  oficina (`?proceso=`); también abre la ficha. El perfil «Confirmador» lo trae.
- **Anular** una gestión o un anticipo: quien la registró o un administrador (las de seguimiento piden
  `gestionar_seguimiento`; las de confirmación, `gestionar_pedidos`).
- **`borrar_notas`**: borra notas (borrado lógico, queda en la auditoría).
- **Administrador**: «Ver a» una persona o al equipo en Mi día (los administradores no salen en la lista), las
  etiquetas, los motivos, las carteras, el reparto y darle un pedido a alguien. Quien gestiona pedidos recibe los
  motivos activos (para cancelar).

## Reglas propias

1. **Confirmar o cancelar es una marca**. El token de Dropi es de solo lectura: la persona marca aquí y lo pasa
   a mano en dropi.co. La marca saca el pedido de la ruta y lo deja en «Por pasar a Dropi» hasta que la
   sincronización trae la salida de pendiente. Pasados `minutos_espera_reflejo` (ajustes, 60 por omisión), a
   quien marcó le llega un aviso (`marca_sin_reflejar:{gestion}`, una vez por marca).
2. **Atribución** (GES-08): cada salida de pendiente que trae la sincronización se atribuye a la última marca
   vigente del pedido; si no hay, queda «sin marcar». Si Dropi lo sacó sin marca, durante
   `HORAS_PARA_MARCAR_TARDE` (24 h) todavía se puede marcar: la marca tardía toma esa salida. Si dos marcan
   tarde a la vez, gana una y la otra recibe `409 pedido_no_pendiente` (el `UPDATE … WHERE usuario_id IS
   NULL` se vuelve a evaluar al esperar el bloqueo).
3. **Anular** (GES-07) una marca con salidas atribuidas las pasa a la marca anterior o las deja sin marcar.
4. **Mi día** (GES-01, GES-04): los pendientes por color (día 3 o más, día 2, día 1), dentro de cada color
   primero lo que no tiene gestión y al final lo trabajado hoy, del más viejo al más nuevo; hasta 300
   tarjetas. Los conteos son sobre todos. Un programado para otro día se esconde hasta ese día (GES-12) y el
   día que toca, a quien lo programó le llega un aviso (`programados_hoy:{fecha}:{usuario}`).
5. **Progreso y resultado** (GES-02): uno por pedido (confirmado gana a cancelado y este a gestionado), de hoy,
   de la persona o del equipo. No se compara con ayer (lo pidió el dueño el 09/12/2026).
6. Las marcas solo cuentan para la bandeja y los avisos si son de los últimos `DIAS_DE_UNA_MARCA` (30): así
   la consulta no recorre todo el historial.
7. **Alerta de precio** (GES-13): lo cobrado contra el precio del catálogo vigente el día del pedido (por
   cantidad), si los ajustes la tienen prendida y quien mira ve valores. **Las demás alertas** (GES-14, en
   `dominio/alertas.rs`), en las tarjetas de Mi día y en la ficha, cada una si los ajustes la tienen prendida:
   dirección incompleta (la regla del sistema anterior: 8 caracteres, algún número y un «#», un «No. 12» o una
   palabra de dirección), otros pedidos activos del cliente (pendientes, por despachar, en camino, en oficina o con
   novedad), su historial (si alguno de sus otros pedidos terminó devuelto o cancelado) y la cantidad inusual
   (desde `cantidad_inusual` unidades). Las marcas del cliente (CLI-04, de `clientes`) salen siempre. Las del
   cliente (otros pedidos, historial y marcas), solo para quien ve clientes.
8. **Notas**: texto de hasta 1.000 caracteres, hasta 10 etiquetas. **Etiquetas**: hasta 40 activas; una que
   ya está en una nota no se borra (`409 etiqueta_en_uso`), se desactiva. Las etiquetas de una nota salen en
   el orden de las etiquetas.
9. **Anticipos** (GES-17): uno vigente por pedido; monto de 1 a 10.000.000 en la unidad menor de la moneda;
   medio de pago de una lista; el comprobante debe ser un archivo de la misma empresa (si no, `422`).
10. **WhatsApp** (NOT-02, NOT-03): primero las plantillas activas de alguno de los productos del pedido (los del
    catálogo que eligió la plantilla, desde el 13/12/2026) y luego las generales, rellenas con sus datos; `{anticipo}` es el del anticipo vigente o el de los ajustes. Viene
    elegida la única que sirve para el aviso en que va el pedido (y si se pidió anticipo). NOT-11 (17/12/2026):
    los precios por cantidad de hoy de los productos del catálogo del pedido (de `productos`, en el orden de sus
    líneas). `{precio_1}` a `{precio_20}` son los del primero que tiene precios (vacío si no tiene esa cantidad:
    así todos los de un mensaje son del mismo producto); `{precios}` los lista todos, uno por línea y con lo que se
    ahorra frente al precio de una unidad (con varios productos, cada lista bajo el nombre que trae el pedido). En
    una plantilla de productos, solo los de esos productos. Los precios se leen solo si alguna plantilla del pedido
    escribe uno.
11. La línea de tiempo va de lo más nuevo a lo más viejo e incluye la llegada del pedido.
12. **Cartera** (fase 8): países enteros (también las cuentas que se conecten después) o cuentas sueltas por
    persona. Una cuenta la atienden quienes la tienen en su cartera; si nadie la tiene, quienes no tienen
    cartera; sin ninguna cartera, todos atienden todo, como antes. Solo cuentan las carteras de quienes confirman
    hoy (activas, con `gestionar_pedidos`, sin ser administradoras): la de alguien que se fue no le quita cuentas
    a nadie. Se guarda la cartera entera de una persona con la `version` de todas (`409 registro_cambiado`).
    **Es un reparto del trabajo, no un permiso**: la búsqueda y la ficha siguen siendo de toda la empresa (o de
    la tienda de trabajo, regla 27).
13. **Qué ve cada persona en Mi día y en la bandeja**: lo que le asignaron o tomó; lo libre de sus cuentas; lo
    que otra está gestionando (al final de su color, con quién lo tiene), y lo que marcó ella. No ve lo repartido
    o asignado a otra ni lo de cuentas que no atiende. Sus conteos, su ruta y su progreso son de eso. El equipo
    ve todo, con quién tiene cada pedido.
14. **Toma** (GES-15): al abrir «Gestionado» o el WhatsApp, quien gestiona toma el pedido por 15 minutos
    (`DURACION_DE_LA_TOMA`); registrar una gestión o cerrar el panel lo suelta. Lo decide la base (`INSERT … ON
    CONFLICT … DO UPDATE … WHERE` la toma vencida o propia): si dos lo abren a la vez, una recibe
    `409 pedido_tomado`, con el nombre de quien lo tiene (`409 pedido_asignado` si se lo dieron a otra). No impide
    gestionarlo: la pantalla avisa.
15. **Reparto** (GES-16): solo los pendientes de la ruta sin nadie, en el orden de la ruta. Cada uno vuelve a
    quien lo gestionó la última vez, si lo atiende (el cliente sigue con la misma persona); los demás van a quien
    menos tiene entre quienes atienden su cuenta (contando lo que ya tenía asignado), y en un empate a quien va
    primero. No pisa una toma vigente. «Quitar el reparto» quita solo lo repartido.
16. **Asignación a mano**: un administrador le da un pedido pendiente a quien confirma (pisa la toma o el
    reparto) o lo deja libre. Lo repartido o asignado a alguien que deja de confirmar vuelve a estar libre. Lo
    que sale de pendiente deja de estar asignado.
17. **Motivos de cancelación** (CFG-04, fase 8): los del proceso de confirmación, de 2 a 60 caracteres, sin
    repetir el nombre (sin importar mayúsculas ni tildes: `409 motivo_repetido`), hasta 30 activos
    (`409 demasiados_motivos`), con la `version` que se leyó. Uno que ya está en una gestión (aunque se haya
    anulado) no se borra (`409 motivo_en_uso`), se desactiva: lo ya cancelado lo conserva. Cambiarle el nombre
    cambia cómo se ven los cancelados que lo tienen.
18. **Cancelar con motivo** (GES-06): si la empresa tiene motivos activos, un cancelado (también la marca tardía)
    lleva uno de ellos; si no, `422` en `motivo_id` («Elige por qué se canceló.»). Sin motivos activos se cancela
    como antes. Solo los cancelados llevan motivo. El motivo sale con la gestión (`motivo_id` y `motivo`) en Mi
    día, la bandeja y la línea de tiempo, y en la auditoría de la anulación.
19. **Seguimiento** (GES-18, GES-19, fase 8): los pedidos que Dropi tiene en novedad o en oficina (sin los
    retirados), cada proceso con sus resultados: en novedad contactado, sin respuesta, programado (de mañana a 90
    días), solucionado o devolución pedida; en oficina aviso 1, aviso 2, contactado, sin respuesta o devolución
    pedida. Nota de hasta 1.000 caracteres. Solucionado y devolución pedida **cierran** el seguimiento: el pedido
    espera a que Dropi lo cambie (se hacen además a mano en dropi.co, el token es de solo lectura).
20. **Desde cuándo**: cuenta solo lo registrado desde la última vez que el pedido entró a su grupo (el historial
    de `pedidos`): si sale de novedad y vuelve a entrar, empieza de cero. El semáforo es por los días en el grupo
    (día 1 entró hoy, día 2 ayer, día 3 antier o antes).
21. **Turno**: por seguir (nadie lo siguió hoy), seguido hoy, programado (para otro día) y esperando a Dropi
    (cerrado); dentro de cada turno, del que lleva más tiempo en el grupo al más nuevo. Hasta 300 por proceso;
    los conteos, de los dos procesos y sobre todos. Quien tiene cartera ve lo de las cuentas que atiende (la
    misma regla que en Mi día); un administrador, todo.
22. **Registrar** se hace con el pedido bloqueado para compartir (`FOR SHARE`): si Dropi ya lo sacó de ese grupo,
    `409 pedido_sin_seguimiento` («Este pedido ya no está en novedad: Dropi ya lo cambió. Recarga la lista.»).
    Las gestiones de seguimiento **no cuentan** en Mi día, en el desempeño ni en los cortes (son de
    confirmación); salen en la línea de tiempo de la ficha. Se anulan con `DELETE /gestiones/{id}` (la auditoría
    `gestion.anulada` lleva el proceso y el resultado, nunca la nota).
23. **El texto de la novedad** (`novedad` de `pedidos`, lo que reporta la transportadora) sale en la tarjeta, en
    la ficha y en `{novedad}` solo mientras el pedido está en novedad (Dropi lo deja después), y solo para quien
    ve clientes: puede traer el nombre del cliente.
24. **WhatsApp del seguimiento**: con `?proceso=novedad` u `oficina`, las plantillas de ese contexto (de
    `notificaciones`). En novedad se abre sola la única que hay (o la única de su producto); en oficina, la del
    aviso, como en confirmación. En oficina, `{oficina}` es la oficina elegida (`?oficina=`, una de la ciudad del
    pedido: si no, `422` en `oficina`), la primera de la ciudad o, si no hay, la dirección del pedido cuando ya
    dice que reclama en oficina; la respuesta trae las oficinas para elegir otra.
25. **Oficinas de la ciudad** (ENV-08): las activas de la empresa en el municipio del pedido (o, si no se
    reconoció, por el nombre de la ciudad y el departamento), primero las de su transportadora y luego las más
    usadas; hasta 20. Salen en la ficha para copiar la dirección en Dropi.
26. **Transportadora recomendada** (ENV-12): la de la ciudad del pedido (`envios`) y, si sus productos del catálogo
    van con otra allí, una línea por grupo de productos (con sus nombres) y la de la ciudad para «los demás»
    (`dominio/recomendada.rs`). Avisa que Dropi lo tiene con otra solo si hay una sola línea y la transportadora del
    pedido no es ni la recomendada ni la alterna.
27. **La tienda de trabajo** (EMP-22): con una tienda elegida arriba (`X-Notiasis-Tienda`, en el
    `ActorDeEmpresa`), son solo de ella los pendientes de Mi día (y sus conteos, ruta y avance), los resultados de
    hoy y los marcados (por `pedidos::api::de_la_fuente`), «Por pasar a Dropi», novedades y oficina, y el reparto:
    los pendientes, la carga de cada persona, «Repartir» y «Quitar el reparto» (la auditoría dice la tienda). Las
    cuentas del reparto siguen siendo todas: con ellas se arman las carteras. La ficha, la toma y la asignación a
    mano no cambian con la tienda.

## Pruebas

```bash
cargo test -p gestion                       # dominio y casos de uso con dobles (sin base)
cargo test -p app --test gestion            # con PostgreSQL: el recorrido, marca tardía, avisos, notas, vista, precios por cantidad
cargo test -p app --test reparto            # con PostgreSQL: carteras por país, la toma a la vez, reparto, salida
cargo test -p app --test motivos            # con PostgreSQL: motivos, cancelar con motivo, otra empresa, REP-07
cargo test -p app --test marcas             # con PostgreSQL: marcas del cliente y alertas de Mi día y la ficha
cargo test -p app --test seguimiento        # con PostgreSQL: novedades y oficina, turnos, 409, anular, oficinas, WhatsApp
cargo test -p app --test matriz_de_acceso   # cada ruta con y sin permiso, y con recursos de otra empresa
cargo test -p app --test tiendas            # con PostgreSQL: con una tienda, Mi día, la bandeja y el reparto son solo suyos
make e2e                                    # e2e/pruebas/gestion.spec.ts (recorrido en el celular), reparto.spec.ts, motivos.spec.ts, alertas.spec.ts, seguimiento.spec.ts, tiendas.spec.ts y carga.spec.ts
```
