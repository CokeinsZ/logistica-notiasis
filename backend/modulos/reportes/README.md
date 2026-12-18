# Módulo `reportes`

El tablero de pedidos y el desempeño del equipo (fase 6): cuántos pedidos hay en cada grupo, por día,
transportadora, ciudad y estado, el valor entregado por moneda, los clientes con más de un pedido y los resultados
de quienes confirman, hoy y día por día (REP-01 a REP-05, CLI-03). En la fase 8, los motivos de cancelación por
producto (REP-07), cómo le fue a cada transportadora en cada ciudad (ENV-10) y la efectividad real de cada persona
(REP-06). En la fase 10, las cifras reales con las que se llena la calculadora (CAL-05; la calculadora corre en el
navegador). Lee las vistas que publican `pedidos` y `gestion`, y les suma los totales de los pedidos que ya se
borraron (sus únicas tablas).

Sigue la plantilla de [`envios`](../envios/README.md): capas, reglas y cómo agregar un caso de uso.

## Qué tiene

| | |
|---|---|
| Esquema | `reportes`: `pedidos_borrados`, `productos_borrados`, `resultados_borrados`, `sin_marcar_borrados`, `cancelaciones_borradas`, `cancelaciones_por_producto_borradas` y `efectividad_borrada`, los totales de lo que borró el [borrado mensual](../../../docs/borrado-mensual.md), sin datos personales. Cada total lleva su tienda (`fuente_id`; nulo en lo borrado antes del 17/12/2026); `pedidos_borrados` lleva además la suma de los fletes (`flete`, para la calculadora; nula en lo borrado antes del 18/12/2026). Lee `pedidos.v_pedido`, `v_linea`, `v_fuente_del_pedido` (la tienda de cada pedido), `gestion.v_gestion`, `v_atribucion` y `v_motivo` (sin datos personales, con la RLS de quien consulta) |
| Fachada (`api.rs`) | El puerto `Equipo` (nombres de las personas y quiénes confirman), que implementa `crates/app/src/reacciones.rs` con `empresas`. Para el borrado mensual (`crates/app/src/borrado.rs`): `guardar_totales` de los pedidos que se van a borrar (con su tienda) y `huella`, todo lo que muestran los reportes de la empresa o de una tienda, para comparar antes y después. EMP-19: `exportar` (los totales de lo borrado en CSV). |
| Casos de uso | `aplicacion/tablero.rs` (ahora mismo, el periodo y las transportadoras por ciudad; sus reglas, en `dominio/rendimiento.rs`), `aplicacion/desempeno.rs` (hoy, día por día, los motivos de cancelación y la efectividad real; sus reglas, en `dominio/cancelaciones.rs` y `dominio/efectividad.rs`), `aplicacion/calculadora.rs` (las cifras reales de la calculadora; sus reglas, en `dominio/calculadora.rs`) |
| Otros módulos | La zona horaria de la empresa, con `configuracion::api::zona_horaria` (`infraestructura/otros_modulos.rs`) |
| Rutas | `GET /tablero/ahora?desde=&hasta=` · `GET /tablero/periodo?desde=&hasta=` · `GET /tablero/transportadoras-por-ciudad?desde=&hasta=` · `GET /desempeno/hoy` · `GET /desempeno?desde=&hasta=` · `GET /desempeno/motivos?desde=&hasta=` · `GET /desempeno/efectividad?desde=&hasta=` · `GET /calculadora/cifras?desde=&hasta=` |
| Pantalla | `frontend/src/modulos/reportes/`: el tablero en `/app/tablero`, el desempeño (con los cortes de `cortes`) en `/app/desempeno` y la calculadora en `/app/calculadora` (sus fórmulas, en `calculadora.ts`) |

Quién puede qué:

- **`ver_pedidos`**: el tablero, con las transportadoras por ciudad, y la calculadora con sus cifras reales. El valor
  entregado y el precio y el flete promedio de la calculadora salen solo con **`ver_valores`**.
- **`ver_desempeno`**: el desempeño de todo el equipo, con los motivos de cancelación y la efectividad real (en el
  sistema anterior, solo el administrador). Lo propio de cada persona está en Mi día (`gestion`).

## Reglas propias

Son las del sistema anterior (`dropiMetricas_` y `desempeno_`), con las diferencias de
[docs/diseno/paridad-fase-6.md](../../../docs/diseno/paridad-fase-6.md).

1. **Confirmados** = total − pendientes − cancelados (todo lo que avanzó).
2. **Por moneda**: el valor entregado se suma por moneda; nunca se mezclan monedas.
3. **Agrupaciones** (una sola consulta con `GROUPING SETS`):
   - los días, solo los que tienen pedidos, del más viejo al más nuevo;
   - las transportadoras, de más a menos pedidos (sin transportadora: «Sin transportadora»);
   - las 60 ciudades con más pedidos, con su municipio si se reconoció;
   - los estados de más a menos pedidos (los de varios países con el mismo nombre van juntos). Desde el 13/12/2026 el
     tablero no muestra esta tabla (lo pidió el dueño); la API la sigue dando porque la usa la prueba de paridad.
4. **Periodo** del tablero: sin fechas, hoy; una sola fecha, ese día; hasta dos años. Las fechas al revés son un
   error (422).
5. **Duplicados** (CLI-03): por cliente reconocido por su celular, los pedidos de más (Σ pedidos − 1), cuántos
   clientes y cuántos pedidos no tienen celular. La lista trae hasta 150 clientes, el de primer pedido más
   reciente primero, cada uno con sus pedidos del más viejo al más nuevo y sin datos personales.
6. **Resultado que gana** (REP-05): por pedido, día y persona, confirmado gana a cancelado y este a gestionado
   (aviso o programado); a igual resultado, el último. Para el equipo, igual pero sin la persona: un pedido
   trabajado por dos cuenta una vez. Las gestiones anuladas no cuentan.
7. **Franjas**: antes de las 12:00, de 12:00 a 18:00 y desde las 18:00, por la hora del resultado que ganó.
8. **Lo borrado**: cada consulta suma a las vistas las filas de las tablas de `reportes`. Al guardarlas, cada
   pedido queda en una sola fila por agrupación, así que las sumas dan lo mismo que antes de borrar. Hoy no se
   compara con ayer (lo pidió el dueño el 09/12/2026).
9. **Día por día**: por omisión los últimos 7 días; si empieza más de 120 días antes del último, empieza 120
   días antes. Cada día trae lo «sin marcar» (salidas de pendiente que nadie marcó).
10. **Personas**: quienes confirman (activas, con `gestionar_pedidos`, sin ser administradores) y quienes
    tienen resultados en el periodo, por nombre.
11. **Motivos de cancelación** (REP-07, fase 8): los pedidos cuyo resultado del equipo en el día fue cancelado
    (la regla 6), con el motivo de ese cancelado (el último del día); el total es el de los cancelados del equipo
    en el día por día y usa sus mismos días. Por motivo, de más a menos pedidos y «sin motivo» al final; por
    producto, un pedido con dos productos cuenta en los dos (sin los retirados). Un producto se reconoce por su
    ID en Dropi: si cambió de nombre, sale el nombre con más pedidos. La lista trae hasta 200 productos, los de
    más cancelados. Lo borrado guarda el nombre del motivo de ese momento (el motivo puede borrarse después).
12. **Transportadoras por ciudad** (ENV-10, fase 8): de los pedidos creados en el periodo, los que la transportadora
    ya recogió (en camino, en oficina, en novedad, entregados, devueltos o perdidos), por ciudad y transportadora
    como las escribe el origen (igual que las tablas del tablero). **Efectividad** = entregados ÷ terminados
    (entregados, devueltos y perdidos). **Días hasta entregar**: la mediana desde el primer cambio a en camino, en
    oficina o novedad hasta el primero a entregado, solo de los pedidos que se guardan y que la sincronización vio
    salir (un pedido que llega ya entregado deja una sola fila en el historial). Las 60 ciudades con más
    despachos; en cada una, de más a menos despachos. Los conteos suman lo borrado y entran en la huella del
    borrado; los días no (lo borrado no guarda historial).
13. **Efectividad real** (REP-06, fase 8): de los pedidos que salieron de pendiente como confirmados (la
    atribución de `gestion`, GES-08: lo que de verdad pasó en Dropi, no solo el botón), cómo van hoy, por quien
    marcó la salida; lo que nadie marcó va a «sin marcar» y el equipo suma todo. Cada pedido cuenta una vez: en su
    última salida confirmada (si volvió a pendiente y otra persona lo confirmó, es de esa otra) y en el día de esa
    salida. **Efectividad** = entregados ÷ terminados (entregados, devueltos, perdidos y cancelados después de
    confirmarlos); lo demás va en curso. Sin los retirados. Usa los días del desempeño (la regla 9). Lo borrado
    guarda el día de esa salida, la persona y el grupo en que quedó el pedido.
14. **La tienda de trabajo** (EMP-22): con una tienda elegida arriba (`X-Notiasis-Tienda`, en el
    `ActorDeEmpresa`), cada consulta del tablero y del desempeño cuenta solo sus pedidos: los de `v_pedido` por su
    fuente y las gestiones y atribuciones por la de su pedido (`v_fuente_del_pedido`, que también tiene los
    retirados: las tiendas suman lo mismo que «Todas»). Lo borrado se guarda con su tienda; lo borrado antes del
    17/12/2026 no la tiene y solo cuenta con «Todas las tiendas». El borrado mensual compara la huella de la
    empresa y la de cada tienda.
15. **La calculadora** (CAL-01 a CAL-05, fase 10): sus fórmulas son las de Optimux
    ([docs/analisis-optimux.md §6](../../../docs/analisis-optimux.md#6-calculadora-c1-a-c9)) y corren en el navegador
    (`frontend/src/modulos/reportes/calculadora.ts`). El servidor solo da las cifras reales de los pedidos creados en
    el periodo, en cada moneda (nunca se mezclan): **% de confirmación** = confirmados ÷ decididos (confirmados y
    cancelados: los pendientes todavía no dicen nada); **% de entrega** = entregados ÷ terminados (entregados,
    devueltos y perdidos, la efectividad de ENV-10); **precio** y **flete promedio** de los confirmados, redondeados
    en la unidad menor. Los porcentajes, con un decimal como el tablero. Suman lo borrado; del flete, solo las filas
    que lo guardaron (desde el 18/12/2026). Las cifras por moneda entran en la huella del borrado.

## Pruebas

```bash
cargo test -p reportes                      # reglas y casos de uso con dobles (sin base)
cargo test -p app --test reportes           # con PostgreSQL: el tablero con dos monedas, duplicados, resultado
                                            # que gana y franjas
cargo test -p app --test motivos            # con PostgreSQL: los motivos de cancelación por producto (REP-07)
cargo test -p app --test transportadoras_por_ciudad   # ENV-10, con el historial de la sincronización
cargo test -p app --test efectividad_real   # REP-06, con las salidas de pendiente que atribuye la sincronización
cargo test -p app --test calculadora        # CAL-05: las cifras por moneda, el dinero con ver_valores, la tienda y el borrado
cargo test -p app --test borrado            # el borrado mensual: los reportes dan lo mismo antes y después
cargo test -p app --test tiendas            # con una tienda, el tablero y el desempeño son solo suyos, también tras borrar
cargo test -p app --test matriz_de_acceso   # cada ruta con y sin sesión y que no se vea nada de otra empresa
make e2e                                    # e2e/pruebas/tablero.spec.ts, paridad.spec.ts, motivos.spec.ts, tiendas.spec.ts y
                                            # calculadora.spec.ts (sus fórmulas con un caso hecho a mano y la pantalla)
```
